//! Release search settings (feature 068)
//!
//! - GET  /settings/search - the Prowlarr or Jackett feed; the API key is masked
//! - PUT  /settings/search - replace them; they apply now. A masked key keeps the stored
//!   one, for the stored server only
//! - POST /settings/search/preview - what a PUT would do
//! - POST /settings/search/test - ask the server what it offers (`t=caps`), with the
//!   settings in the body or the saved ones

use super::assistant::Preview;
use super::settings::{body, invalid, preview, saved_message, update, AppState};
use crate::error::ApiError;
use axum::{
    body::Bytes,
    extract::{rejection::JsonRejection, State},
    routing::{get, post},
    Json, Router,
};
use putio_sync_core::config::Config;
use putio_sync_core::search::{SearchConfig, SearchKind};
use putio_sync_precheck::search::{SearchError, Torznab};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Every field is read on each search
const LIVE: &[&str] = &["kind", "url", "api_key", "timeout_secs", "limit"];
const WHEN: &str = "Applies now";

/// The settings routes of this group
pub(crate) fn settings_router() -> Router<AppState> {
    Router::new()
        .route("/search", get(get_search).put(put_search))
        .route("/search/preview", post(preview_search))
        .route("/search/test", post(test_search))
}

pub(crate) fn live_search() -> (&'static [&'static str], &'static str) {
    (LIVE, WHEN)
}

/// The config with the key shown as the mask
pub(crate) fn search_view(config: &Config) -> SearchConfig {
    config.search.masked()
}

/// GET body
#[derive(Serialize)]
struct Full {
    #[serde(flatten)]
    settings: SearchConfig,
    /// Whether release search is on: a server is set
    enabled: bool,
    /// What a feed address looks like, for each kind
    url_hints: Value,
    live: &'static [&'static str],
}

fn full(config: &Config) -> Full {
    Full {
        settings: search_view(config),
        enabled: config.search.is_configured(),
        url_hints: json!({
            "prowlarr": SearchKind::Prowlarr.url_hint(),
            "jackett": SearchKind::Jackett.url_hint(),
        }),
        live: LIVE,
    }
}

async fn get_search(State(state): State<AppState>) -> Json<Full> {
    let config = state.config.read().await;
    Json(full(&config))
}

async fn put_search(
    State(state): State<AppState>,
    settings: Result<Json<SearchConfig>, JsonRejection>,
) -> Result<Json<Value>, ApiError> {
    let settings = body(settings)?;
    let before = state.config.read().await.search.api_key.clone();
    let mut changed = update(&state, search_view, |config| {
        config.search = settings
            .try_unmasked(&config.search)
            .map_err(ApiError::BadRequest)?;
        config.search.normalize().map_err(invalid)?;
        Ok(())
    })
    .await?;
    let config = state.config.read().await.clone();
    // The view shows the key as the mask, so a new key is not a visible change
    if before != config.search.api_key && !changed.iter().any(|f| f == "api_key") {
        changed.push("api_key".to_string());
    }
    let (live, when) = live_search();
    let mut out = serde_json::to_value(full(&config)).unwrap_or_default();
    out["message"] = Value::String(saved_message("Release search", &changed, live, when, &[]));
    Ok(Json(out))
}

async fn preview_search(
    State(state): State<AppState>,
    settings: Result<Json<SearchConfig>, JsonRejection>,
) -> Result<Json<Preview>, ApiError> {
    let settings = body(settings)?;
    Ok(preview(&state, search_view, live_search(), |c| {
        c.search = settings.unmasked(&c.search);
        c.search.normalize().map_err(invalid)?;
        Ok(())
    })
    .await)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct TestBody {
    search: Option<SearchConfig>,
}

/// What a failed test says. Fixed sentences: the server's own words are not repeated.
fn failure(e: &SearchError) -> &'static str {
    match e {
        SearchError::NotConfigured => "No server address is set.",
        SearchError::BadUrl => "The server address is not valid.",
        SearchError::Unreachable => "The server could not be reached. Check the address.",
        SearchError::Timeout => "The server did not answer in time.",
        SearchError::Key => "The server refused the API key.",
        SearchError::Status(404) => {
            "The server answered, but found nothing at this address. Check the feed address."
        }
        SearchError::Status(_) => "The server answered with an error.",
        SearchError::Redirected => {
            "The server sent the request to another address, which was not followed."
        }
        SearchError::TooLarge => "The server's answer was too large.",
        _ => "The answer is not a Torznab feed. Check the feed address.",
    }
}

/// POST /settings/search/test
///
/// The body is optional: `{"search": {...}}` tests unsaved settings, and a masked key
/// stands for the stored one (for the stored server only). A completed test is always
/// 200 with `ok`; settings that are not valid are 400.
async fn test_search(State(state): State<AppState>, raw: Bytes) -> Result<Json<Value>, ApiError> {
    let parsed: TestBody = if raw.iter().all(u8::is_ascii_whitespace) {
        TestBody::default()
    } else {
        serde_json::from_slice(&raw)
            .map_err(|e| ApiError::BadRequest(format!("invalid body: {e}")))?
    };
    let stored = state.config.read().await.search.clone();
    let mut settings = match parsed.search {
        Some(sent) => sent.try_unmasked(&stored).map_err(ApiError::BadRequest)?,
        None => stored,
    };
    settings.normalize().map_err(invalid)?;
    let client = match Torznab::new(&settings) {
        Ok(client) => client,
        Err(e) => return Ok(Json(json!({ "ok": false, "message": failure(&e) }))),
    };
    Ok(Json(match client.caps().await {
        Ok(caps) => json!({
            "ok": true,
            "message": "The server answered.",
            "server_title": caps.title,
            "search": caps.search,
            "categories": caps.categories.len(),
        }),
        Err(e) => {
            tracing::debug!(server = %client.server(), error = %e, "Search server test failed");
            json!({ "ok": false, "message": failure(&e) })
        }
    }))
}
