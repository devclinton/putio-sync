//! Release search through the user's own Prowlarr or Jackett (feature 068)
//!
//! - GET  /search/status - whether a server is set, and what the page needs to draw itself
//! - GET  /search?q=&cat= - search the server; results carry an id, never a link
//! - POST /search/check - the 042 release check of one result, on demand
//! - POST /search/add - add one result to the provider, after the same check
//!
//! With no `[search].url` only `/search/status` answers (`enabled: false`); the others are
//! 404 and nothing runs in the background.
//!
//! A result's download link can hold the search server's API key (Prowlarr writes it into
//! the link), so links and magnets stay here: results are kept for a short while under a
//! random id and the page adds a result by that id. The link is fetched by putio-sync from
//! the search server only; the provider is handed a magnet or the .torrent bytes, never the
//! link, and the search server never sees the provider's token.

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{rejection::JsonRejection, Query as UrlQuery, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use putio_sync_client::{Feature, RemoteId};
use putio_sync_core::config::Config;
use putio_sync_core::rules::RuleSet;
use putio_sync_core::search::SearchConfig;
use putio_sync_db::models::{Origin, TransferOrigin};
use putio_sync_precheck::policy::Key;
use putio_sync_precheck::search::{
    verdict, Check, Query, Release, SearchError, Source, Torznab, Via, MAX_CATEGORIES,
    MAX_QUERY_CHARS,
};
use putio_sync_precheck::Prechecker;
use serde::Deserialize;
use serde_json::{json, Value};
use tracing::{info, warn};

use crate::error::ApiError;
use crate::handlers::transfers;
use crate::models::transfers::AddTransferRequest;
use crate::AppState;

/// How long a search's results can be added from
const KEEP: Duration = Duration::from_secs(15 * 60);
/// Most searches kept at once; the oldest goes first
const KEEP_SEARCHES: usize = 32;
/// Searches one server is asked per minute
const SEARCHES_PER_MINUTE: usize = 20;
/// Checks and adds per minute: each may fetch a .torrent, which an indexer counts
const FETCHES_PER_MINUTE: usize = 60;
const WINDOW: Duration = Duration::from_secs(60);

const NOT_SET_UP: &str = "Release search is not set up";
const GONE: &str = "These results are no longer kept. Search again.";

/// Create the search router
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(search))
        .route("/status", get(status))
        .route("/check", post(check))
        .route("/add", post(add))
}

// ---- kept results ---------------------------------------------------------------------

/// One search's results, kept for [`KEEP`]
struct Kept {
    token: String,
    /// The feed they came from; results of another server are not added
    feed: String,
    at: Instant,
    releases: Vec<Release>,
}

/// Recent searches' results, oldest first. The server holds one ([`KEPT`]); tests hold
/// their own so that one test's searches never push out another's.
#[derive(Default)]
struct KeptSearches(Mutex<VecDeque<Kept>>);

static KEPT: LazyLock<KeptSearches> = LazyLock::new(KeptSearches::default);

impl KeptSearches {
    fn lock(&self) -> std::sync::MutexGuard<'_, VecDeque<Kept>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Keep `releases` and return the token their ids start with
    fn keep(&self, feed: &str, releases: Vec<Release>) -> String {
        let token = uuid::Uuid::new_v4().simple().to_string();
        let mut all = self.lock();
        all.retain(|k| k.at.elapsed() < KEEP);
        while all.len() >= KEEP_SEARCHES {
            all.pop_front();
        }
        all.push_back(Kept {
            token: token.clone(),
            feed: feed.to_string(),
            at: Instant::now(),
            releases,
        });
        token
    }

    /// The kept result `id` (`<token>.<index>`) names, when it came from `feed`
    fn release(&self, id: &str, feed: &str) -> Result<Release, ApiError> {
        let bad = || ApiError::BadRequest("id is not a search result's id".to_string());
        let (token, index) = id.split_once('.').ok_or_else(bad)?;
        let index: usize = index.parse().map_err(|_| bad())?;
        if token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(bad());
        }
        let all = self.lock();
        all.iter()
            .find(|k| k.token == token && k.at.elapsed() < KEEP && k.feed == feed)
            .and_then(|k| k.releases.get(index).cloned())
            .ok_or_else(|| ApiError::NotFound(GONE.to_string()))
    }
}

// ---- rate limits ----------------------------------------------------------------------

static ASKED: LazyLock<Mutex<HashMap<String, VecDeque<Instant>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Count one request of `kind` to `feed`; refuse it over `most` a minute
fn allow(kind: &str, feed: &str, most: usize) -> Result<(), ApiError> {
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    asked.retain(|_, times| times.back().is_some_and(|t| t.elapsed() < WINDOW));
    let times = asked.entry(format!("{kind} {feed}")).or_default();
    while times.front().is_some_and(|t| t.elapsed() >= WINDOW) {
        times.pop_front();
    }
    if times.len() >= most {
        let wait = times
            .front()
            .map_or(WINDOW, |t| WINDOW.saturating_sub(t.elapsed()));
        return Err(ApiError::TooManyRequests {
            retry_after_seconds: wait.as_secs().max(1),
        });
    }
    times.push_back(Instant::now());
    Ok(())
}

// ---- errors ---------------------------------------------------------------------------

/// What the caller is told. The sentences are this program's own: nothing the search
/// server or an indexer wrote, no address and no key.
fn refused(e: SearchError) -> ApiError {
    let said = {
        let mut text = e.to_string();
        if let Some(first) = text.get(..1) {
            text = first.to_uppercase() + &text[1..];
        }
        text
    };
    match e {
        SearchError::NotConfigured => ApiError::NotFound(NOT_SET_UP.to_string()),
        SearchError::BadUrl => ApiError::BadRequest(said),
        SearchError::OtherHost | SearchError::NoSource => ApiError::Unprocessable(said),
        _ => ApiError::BadGateway(said),
    }
}

/// The client for the saved settings; 404 when no server is set
fn client(search: &SearchConfig) -> Result<Torznab, ApiError> {
    Torznab::new(search).map_err(refused)
}

// ---- GET /search/status ---------------------------------------------------------------

async fn status(State(state): State<AppState>) -> Json<Value> {
    let config = state.config.read().await;
    Json(status_of(&config))
}

fn status_of(config: &Config) -> Value {
    let search = &config.search;
    if !search.is_configured() {
        return json!({ "enabled": false });
    }
    json!({
        "enabled": true,
        "kind": search.kind,
        "label": search.kind.label(),
        "server": putio_sync_core::redact::url(&search.url),
        "limit": search.limit,
        "precheck": {
            "enabled": config.precheck.enabled,
            "dry_run": config.precheck.dry_run,
        },
    })
}

// ---- GET /search ----------------------------------------------------------------------

#[derive(Deserialize)]
struct SearchParams {
    #[serde(default)]
    q: String,
    /// Torznab category ids, comma separated
    #[serde(default)]
    cat: String,
}

fn categories(cat: &str) -> Result<Vec<u32>, ApiError> {
    let ids = cat
        .split(',')
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(|c| {
            c.parse::<u32>()
                .map_err(|_| ApiError::BadRequest("cat must be category numbers".to_string()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if ids.len() > MAX_CATEGORIES {
        return Err(ApiError::BadRequest(format!(
            "cat takes at most {MAX_CATEGORIES} categories"
        )));
    }
    Ok(ids)
}

fn result_json(token: &str, index: usize, release: &Release, via: Via) -> Value {
    json!({
        "id": format!("{token}.{index}"),
        "title": release.title,
        "size": release.size,
        "seeders": release.seeders,
        "leechers": release.leechers,
        "published": release.published,
        "indexer": release.indexer,
        "via": via.as_str(),
        "addable": via.addable(),
    })
}

async fn search(
    State(state): State<AppState>,
    UrlQuery(params): UrlQuery<SearchParams>,
) -> Result<Json<Value>, ApiError> {
    let settings = state.config.read().await.search.clone();
    let client = client(&settings)?;
    let text = params.q.trim();
    if text.is_empty() {
        return Err(ApiError::BadRequest("q is required".to_string()));
    }
    if text.chars().count() > MAX_QUERY_CHARS {
        return Err(ApiError::BadRequest(format!(
            "q takes at most {MAX_QUERY_CHARS} characters"
        )));
    }
    let query = Query {
        text: text.to_string(),
        categories: categories(&params.cat)?,
    };
    allow("search", &settings.url, SEARCHES_PER_MINUTE)?;
    let found = client.search(&query).await.map_err(|e| {
        warn!(server = %client.server(), error = %e, "Release search failed");
        refused(e)
    })?;
    info!(server = %client.server(), results = found.len(), "Release search");
    let vias: Vec<Via> = found.iter().map(|r| client.via(r)).collect();
    let token = KEPT.keep(&settings.url, found.clone());
    let results: Vec<Value> = found
        .iter()
        .zip(vias)
        .enumerate()
        .map(|(i, (release, via))| result_json(&token, i, release, via))
        .collect();
    Ok(Json(json!({
        "query": query.text,
        "count": results.len(),
        "limit": client.limit(),
        "results": results,
    })))
}

// ---- POST /search/check and /search/add -----------------------------------------------

#[derive(Deserialize)]
struct Pick {
    id: String,
    /// The folder to save into; 0 or absent for the provider's default
    #[serde(default)]
    parent_id: RemoteId,
    /// Add although the check rejected it
    #[serde(default)]
    force: bool,
    /// The provider to add to, when several are in use (feature 071)
    #[serde(default)]
    provider: Option<String>,
}

/// The check's answer as the page reads it
fn check_json(check: &Check, config: &Config) -> Value {
    let (reason_key, lookup) = match check {
        Check::Rejected(reason) => (Some(reason.key()), None),
        Check::Unknown(why) => (None, Some(*why)),
        _ => (None, None),
    };
    json!({
        "verdict": check.as_str(),
        "reason": check.message(),
        "reason_key": reason_key,
        "lookup": lookup,
        "dry_run": config.precheck.dry_run,
    })
}

/// The 009 folder the result would land in, as the rules name it: a top-level folder's
/// name, or the root. A folder that cannot be read is judged as the root.
async fn folder_of(state: &AppState, parent_id: &RemoteId) -> String {
    if *parent_id == 0 {
        return String::new();
    }
    match state.client.file(parent_id.clone()).await {
        Ok(folder) => folder.name,
        Err(_) => String::new(),
    }
}

/// What the result is added as, and what the 042 check says of it
async fn resolved(
    state: &AppState,
    config: &Config,
    client: &Torznab,
    release: &Release,
    parent_id: &RemoteId,
) -> Result<(Source, Check), ApiError> {
    let source = client.resolve(release).await.map_err(|e| {
        warn!(server = %client.server(), error = %e, "A search result could not be fetched");
        refused(e)
    })?;
    let folder = folder_of(state, parent_id).await;
    let prechecker = Prechecker::new(
        config.precheck.clone(),
        RuleSet::from_config(&config.download),
    );
    let policy = prechecker.policy(&folder, Key::Category(""));
    let limit = Duration::from_secs(config.precheck.lookup_timeout_secs.clamp(1, 30));
    let check = verdict(&prechecker, &policy, &source, limit).await;
    Ok((source, check))
}

/// The provider features this pick needs, asked before the search server is
fn gate_folder(state: &AppState, parent_id: &RemoteId) -> Result<(), ApiError> {
    if *parent_id != 0 {
        putio_sync_client::require_for(&*state.client, parent_id, Feature::SaveIntoFolder)?;
    }
    Ok(())
}

async fn check(
    State(state): State<AppState>,
    pick: Result<Json<Pick>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let config = state.config.read().await.clone();
    let client = client(&config.search)?;
    let Json(pick) = pick.map_err(|r| ApiError::BadRequest(r.body_text()))?;
    gate_folder(&state, &pick.parent_id)?;
    let release = KEPT.release(&pick.id, &config.search.url)?;
    allow("fetch", &config.search.url, FETCHES_PER_MINUTE)?;
    let (_, check) = resolved(&state, &config, &client, &release, &pick.parent_id).await?;
    Ok(Json(check_json(&check, &config)))
}

async fn add(
    State(state): State<AppState>,
    pick: Result<Json<Pick>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let config = state.config.read().await.clone();
    let client = client(&config.search)?;
    let Json(pick) = pick.map_err(|r| ApiError::BadRequest(r.body_text()))?;
    gate_folder(&state, &pick.parent_id)?;
    let release = KEPT.release(&pick.id, &config.search.url)?;
    let via = client.via(&release);
    allow("fetch", &config.search.url, FETCHES_PER_MINUTE)?;
    let (source, check) = resolved(&state, &config, &client, &release, &pick.parent_id).await?;
    if let Check::Rejected(reason) = &check {
        if !config.precheck.dry_run && !pick.force {
            return Err(ApiError::Unprocessable(format!(
                "The release check rejected this result: {}",
                reason.message(putio_sync_precheck::rule::Stage::Before)
            )));
        }
    }
    let request = match source {
        Source::Magnet(link) => AddTransferRequest {
            url: Some(link),
            file_data: None,
            parent_id: pick.parent_id.clone(),
            choice: None,
            choose_first: false,
            provider: pick.provider.clone(),
        },
        Source::Torrent(bytes) => {
            // Asked here so the refusal names the feature, before anything is written
            let to = putio_sync_client::choose(
                &*state.client,
                pick.provider.as_deref(),
                Some(&pick.parent_id),
            )
            .map_err(ApiError::provider_choice)?;
            putio_sync_client::require(to, Feature::TorrentFile)?;
            AddTransferRequest {
                url: None,
                file_data: Some(base64::engine::general_purpose::STANDARD.encode(bytes)),
                parent_id: pick.parent_id.clone(),
                choice: None,
                choose_first: false,
                provider: pick.provider.clone(),
            }
        }
    };
    let transfer = transfers::add_transfer(&state.client, request).await?;
    info!(
        transfer_id = transfer.id.log(),
        via = via.as_str(),
        check = check.as_str(),
        forced = pick.force,
        "Search result added"
    );
    if let Some(db) = state.database.as_ref() {
        let origin = TransferOrigin {
            origin: Origin::Manual,
            watch_folder: None,
        };
        if let Err(e) = db
            .sources()
            .record_transfer_origin(transfer.id.clone(), &origin)
            .await
        {
            warn!(transfer_id = transfer.id.log(), error = %e, "Failed to record transfer origin");
        }
    }
    Ok(Json(json!({
        "transfer": transfer,
        "via": via.as_str(),
        "check": check_json(&check, &config),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(title: &str) -> Release {
        Release {
            title: title.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn kept_results_are_found_by_id_for_their_own_feed_only() {
        let kept = KeptSearches::default();
        let token = kept.keep("http://a.lan/1/api", vec![release("one"), release("two")]);
        let got = kept
            .release(&format!("{token}.1"), "http://a.lan/1/api")
            .unwrap();
        assert_eq!(got.title, "two");
        assert!(matches!(
            kept.release(&format!("{token}.2"), "http://a.lan/1/api"),
            Err(ApiError::NotFound(_))
        ));
        assert!(matches!(
            kept.release(&format!("{token}.0"), "http://b.lan/1/api"),
            Err(ApiError::NotFound(_))
        ));
        for bad in [
            "",
            "x",
            "abc.0",
            &token.to_string(),
            &format!("{token}.-1"),
            "../../etc.0",
        ] {
            assert!(
                matches!(
                    kept.release(bad, "http://a.lan/1/api"),
                    Err(ApiError::BadRequest(_))
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn only_so_many_searches_are_kept() {
        let kept = KeptSearches::default();
        let first = kept.keep("http://keep.lan/1/api", vec![release("first")]);
        for _ in 0..KEEP_SEARCHES {
            kept.keep("http://keep.lan/1/api", vec![release("later")]);
        }
        assert!(kept.lock().len() <= KEEP_SEARCHES);
        assert!(kept
            .release(&format!("{first}.0"), "http://keep.lan/1/api")
            .is_err());
    }

    #[test]
    fn the_limit_refuses_with_a_wait_and_is_per_server() {
        for _ in 0..3 {
            allow("search", "http://limit.lan/1/api", 3).unwrap();
        }
        let Err(ApiError::TooManyRequests {
            retry_after_seconds,
        }) = allow("search", "http://limit.lan/1/api", 3)
        else {
            panic!("the fourth is refused");
        };
        assert!((1..=60).contains(&retry_after_seconds));
        allow("search", "http://other.lan/1/api", 3).unwrap();
        allow("fetch", "http://limit.lan/1/api", 3).unwrap();
    }

    #[test]
    fn categories_are_numbers_and_few() {
        assert_eq!(categories("").unwrap(), Vec::<u32>::new());
        assert_eq!(categories("5000, 5040,").unwrap(), vec![5000, 5040]);
        assert!(categories("tv").is_err());
        assert!(categories("-1").is_err());
        let many = (0..=MAX_CATEGORIES)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(",");
        assert!(categories(&many).is_err());
    }

    #[test]
    fn a_refusal_never_says_where_the_server_is() {
        for e in [
            SearchError::Key,
            SearchError::Unreachable,
            SearchError::Status(500),
            SearchError::OtherHost,
            SearchError::Parse(putio_sync_precheck::search::ParseError::Server {
                code: 100,
                description: "Invalid API Key SECRET at http://p.lan/1/api".to_string(),
            }),
        ] {
            let text = refused(e).to_string();
            assert!(
                !text.contains("SECRET") && !text.contains("p.lan"),
                "{text}"
            );
        }
    }
}
