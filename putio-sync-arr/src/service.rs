//! The download client's items: adding them to Put.io, following them to disk, removing
//! them, and asking the *arr to blocklist the ones that fail

use putio_sync_client::RemoteId;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use putio_sync_client::{error_chain, putio_for, Feature, NewTransfer, Provider};
use putio_sync_core::config::{normalize_arr_category, ArrServer, ArrSettings, PrecheckConfig};
use putio_sync_core::pipeline_gate::PipelineGate;
use putio_sync_core::rules::RuleSet;
use putio_sync_db::models::DownloadStatus;
use putio_sync_db::{
    ArrItem, ArrState, BlocklistState, CheckState, Database, Held, HeldSettle, NewArrItem,
    NewCheck, NewHeld, NewReport, PendingCheck, PutioProgress, ReportKind,
};
use putio_sync_download::{DownloadError, DownloadManager, TreeDecision};
use putio_sync_precheck::fetch::{self, Fetched};
use putio_sync_precheck::policy::Key;
use putio_sync_precheck::putio::{self, OnPutio};
use putio_sync_precheck::{
    Lookup, Metainfo, Outcome, Policy, PrecheckSource, Prechecker, Reason, Stage, Traits,
};
use putio_sync_telemetry::arr as metrics;
use putio_sync_telemetry::labels::{ArrItemState, BlocklistOutcome, HoldResult};
use putio_sync_telemetry::precheck as precheck_metrics;
use serde_json::Value;
use thiserror::Error;
use tokio::sync::Mutex;
use tokio::time::Instant;
use tracing::{debug, info, warn};

use crate::arr_api::ArrApi;
use crate::clients::{self, ClientInfo};
use crate::contact::Contacts;
use crate::infohash;
use crate::path_check::{self, PathCheck, PathStatus};
use crate::view::{self, LocalProgress};
use putio_sync_db::pipeline::NAS_DOWNLOADS_PAUSED;

/// How often a poll may refresh from Put.io (research R7)
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(20);

/// How long an add may take before the *arr's 15 s RPC timeout (042 research R6)
const ADD_BUDGET: Duration = Duration::from_secs(14);

/// Blocklist calls tried before giving up
const MAX_BLOCKLIST_ATTEMPTS: i64 = 5;

/// How long a failed item may be missing from the *arr's queue before the blocklist stops
/// looking; the *arr only lists an item after its next poll, about a minute after a grab
const NOT_FOUND_WINDOW: Duration = Duration::from_secs(600);

/// `putio_status` of a magnet held before Put.io (043)
pub const HELD: &str = "HELD";

/// Held magnets asked about in one pass, one at a time
const HOLD_BATCH: i64 = 20;

/// Seconds since the Unix epoch, the hold's clock
pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// What `torrent-add` was given
#[derive(Debug, Clone)]
pub enum AddSource {
    /// A magnet link
    Magnet(String),
    /// An http(s) URL of a .torrent file (or a magnet link sent as a URL)
    Url(String),
    /// The bytes of a .torrent file
    Metainfo(Vec<u8>),
}

/// Result of an add
#[derive(Debug, Clone)]
pub enum AddOutcome {
    /// A new item
    Added(ArrItem),
    /// The hash was already tracked; Put.io was not called
    Duplicate(ArrItem),
}

/// An id from `torrent-get` / `torrent-remove`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemId {
    /// Info hash, any case
    Hash(String),
    /// The Transmission id
    Id(i64),
}

/// An item with what a client view needs (011 and 067)
#[derive(Debug, Clone)]
pub struct Snapshot {
    /// The item
    pub item: ArrItem,
    /// Its local download
    pub local: LocalProgress,
    /// Whether the processing pipeline (038) still has a step to run on it
    pub gated: bool,
    /// When it was added, Unix seconds
    pub added_on: i64,
    /// When its row last changed, Unix seconds
    pub changed_on: i64,
}

/// Most files [`ArrService::files_on_disk`] lists for one item
pub const MAX_LISTED_FILES: usize = 5000;

/// Deepest folder level [`ArrService::files_on_disk`] reads
const MAX_LISTED_DEPTH: usize = 16;

/// Collect the regular files under `path` into `out` as `<prefix>/<...>` with their sizes
fn list_files(path: &Path, prefix: &str, depth: usize, out: &mut Vec<(String, u64)>) {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return;
    };
    if meta.is_file() {
        out.push((prefix.to_string(), meta.len()));
        return;
    }
    if !meta.is_dir() || depth >= MAX_LISTED_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_LISTED_FILES {
            return;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        list_files(&entry.path(), &format!("{prefix}/{name}"), depth + 1, out);
    }
}

/// Errors whose text goes back to the *arr as the RPC `result`
#[derive(Debug, Error)]
pub enum ArrError {
    /// No valid btih in the magnet
    #[error("invalid magnet link")]
    InvalidMagnet,
    /// Not a .torrent, or it could not be fetched
    #[error("invalid torrent file")]
    InvalidTorrent,
    /// `download-dir` outside the target directory
    #[error("download-dir must be inside {0}")]
    OutsideTarget(String),
    /// Put.io refused to create the folder or transfer
    #[error("Put.io refused the transfer: {0}")]
    Refused(String),
    /// Database failure
    #[error("internal error: {0}")]
    Internal(String),
}

impl From<putio_sync_db::DbError> for ArrError {
    fn from(e: putio_sync_db::DbError) -> Self {
        ArrError::Internal(e.to_string())
    }
}

/// The error an item flagged fake by the operator reports to the *arr
const FLAGGED_FAKE: &str = "flagged fake by the operator";

/// A release being added, for [`ArrService::reject`]
struct Release<'a> {
    hash: &'a str,
    name: Option<String>,
    category: &'a str,
    source: PrecheckSource,
    /// Magnets: the lookup result and the cache that answered
    lookup: Option<&'static str>,
    cache: Option<&'a str>,
}

/// What the check decided for one add, and how
struct Checked {
    outcome: Outcome,
    policy: Policy,
    /// Magnets: the lookup result and the cache that answered
    lookup: Option<&'static str>,
    cache: Option<String>,
}

/// The torrent bytes or magnet to hand to Put.io
enum Payload {
    Magnet(String),
    Torrent(Vec<u8>),
}

/// How long a category's Put.io folder id is trusted before it is listed again
const CATEGORY_FOLDER_TTL: Duration = Duration::from_secs(300);

/// The *arr download client
pub struct ArrService {
    client: Arc<dyn Provider>,
    db: Arc<Database>,
    downloads: Arc<DownloadManager>,
    /// Swapped by [`ArrService::apply`] when the settings are saved (feature 018)
    settings: std::sync::RwLock<Arc<ArrSettings>>,
    target: PathBuf,
    http: reqwest::Client,
    /// For .torrent URLs: stops at a redirect to `magnet:`
    fetch_http: reqwest::Client,
    /// The release pre-check (042); `None` leaves it off
    precheck: Option<Prechecker>,
    contacts: Contacts,
    /// Serialises adds so two of the same hash can't race
    add_lock: Mutex<()>,
    /// Last refresh; held during one, which makes refreshes single-flight
    last_refresh: Mutex<Option<Instant>>,
    /// Held while blocklist calls run, so a slow *arr never queues a second pass
    blocklist_lock: Mutex<()>,
    /// One discovery at a time (feature 018, R9)
    discovery: Mutex<()>,
    /// Per application, whether it is in an announced outage (feature 057)
    outages: std::sync::Mutex<HashMap<String, Arc<putio_sync_core::health::Outage>>>,
    outage_threshold: Duration,
    /// Put.io folder ids by category, to skip the folder listing on each add
    category_folders: std::sync::Mutex<HashMap<String, (i64, Instant)>>,
    /// The provider a category's releases go to, where `[arr.categories.<name>]` names
    /// one (feature 071); the others go to the default provider
    category_providers: HashMap<String, String>,
    /// What each saved application has for putio-sync, by [`url_key`] (feature 018, R4)
    clients: std::sync::RwLock<HashMap<String, ClientInfo>>,
    /// When each pending item was first missing from the *arr's queue; a restart starts
    /// the window again
    not_found_since: Mutex<HashMap<String, Instant>>,
    not_found_window: Duration,
    /// What the processing pipeline still has to do (038); `None` until it is set
    gate: std::sync::RwLock<Option<Arc<dyn PipelineGate>>>,
}

/// The cache key for a server URL
pub fn url_key(url: &str) -> String {
    url.trim().trim_end_matches('/').to_ascii_lowercase()
}

impl ArrService {
    /// `target` is the sync's local target directory
    pub fn new(
        client: Arc<dyn Provider>,
        db: Arc<Database>,
        downloads: Arc<DownloadManager>,
        settings: ArrSettings,
        target: PathBuf,
    ) -> Self {
        Self {
            client,
            db,
            downloads,
            settings: std::sync::RwLock::new(Arc::new(settings)),
            target,
            http: reqwest::Client::new(),
            fetch_http: fetch::client(),
            precheck: None,
            contacts: Contacts::default(),
            add_lock: Mutex::new(()),
            last_refresh: Mutex::new(None),
            blocklist_lock: Mutex::new(()),
            discovery: Mutex::new(()),
            category_folders: std::sync::Mutex::new(HashMap::new()),
            category_providers: HashMap::new(),
            clients: std::sync::RwLock::new(HashMap::new()),
            not_found_since: Mutex::new(HashMap::new()),
            not_found_window: NOT_FOUND_WINDOW,
            gate: std::sync::RwLock::new(None),
            outages: std::sync::Mutex::new(HashMap::new()),
            outage_threshold: putio_sync_core::health::OUTAGE_THRESHOLD,
        }
    }

    /// How long an application must stay unreachable before `arr.unreachable` is sent
    pub fn with_outage_threshold(mut self, threshold: Duration) -> Self {
        self.outage_threshold = threshold;
        self
    }

    /// Send `arr.unreachable` / `arr.recovered` from one read of `server` (feature 057):
    /// `error` is the failure's kind, `None` when it answered
    fn note_reachability(&self, server: &ArrServer, error: Option<&'static str>) {
        use putio_sync_core::events::{self, Payload};
        use putio_sync_core::health::{Edge, Outage};
        let outage = self
            .outages
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(url_key(&server.url))
            .or_insert_with(|| Arc::new(Outage::new(self.outage_threshold)))
            .clone();
        // Any answer, a refused key included, means it is reachable
        let down = error.filter(|kind| matches!(*kind, "unreachable" | "timed_out"));
        let edge = match down {
            Some(_) => outage.failed(),
            None => outage.ok(),
        };
        let kind = server.kind.as_str().to_string();
        // Scheme, host and port only: the path can hold a secret
        let url = putio_sync_core::redact::url(&server.url)
            .trim_end_matches('…')
            .trim_end_matches('/')
            .to_string();
        match edge {
            Some(Edge::Down { since }) => {
                events::emit(Payload::ArrUnreachable(events::ArrUnreachable {
                    kind,
                    url,
                    since,
                    error: down.unwrap_or("unreachable").to_string(),
                }));
            }
            Some(Edge::Up {
                since,
                outage_seconds,
            }) => {
                events::emit(Payload::ArrRecovered(events::ArrRecovered {
                    kind,
                    url,
                    since,
                    outage_seconds,
                }));
            }
            None => {}
        }
    }

    /// Hold items back from the *arr while the pipeline has file-changing steps due (038)
    pub fn set_gate(&self, gate: Arc<dyn PipelineGate>) {
        *self.gate.write().unwrap() = Some(gate);
    }

    /// The step still due for `item`, if the pipeline has one
    fn gated(&self, item: &ArrItem) -> Option<String> {
        let id = item.transfer_id.clone()?;
        let gate = self.gate.read().unwrap().clone()?;
        gate.pending(&format!("transfer:{id}"))
    }

    /// The last [`ClientInfo`] read for the application at `url`
    pub fn client_info(&self, url: &str) -> Option<ClientInfo> {
        self.clients
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&url_key(url))
            .cloned()
    }

    /// Re-read one application's putio-sync clients. `port` and `hosts` say what points
    /// at putio-sync (R6). Without a key there's nothing to read.
    pub async fn refresh_client_info(
        &self,
        server: &ArrServer,
        port: u16,
        hosts: &[String],
    ) -> Option<ClientInfo> {
        let key = server.api_key.as_deref()?;
        let api = ArrApi::new(server.kind, &server.url, key, self.http.clone());
        let info = clients::read_clients(&api, port, hosts, self.client_info(&server.url)).await;
        if let Some(error) = info.last_error {
            warn!(url = %server.url, error, "Could not read the categories from the arr");
        }
        self.note_reachability(server, info.last_error);
        self.clients
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(url_key(&server.url), info.clone());
        Some(info)
    }

    /// Check that the application at `server` can see the download folder, which its
    /// putio-sync client at `client_host` reports (R10). The result is kept with its
    /// [`ClientInfo`].
    pub async fn check_path(&self, server: &ArrServer, client_host: &str) -> Option<PathCheck> {
        let key = server.api_key.as_deref()?;
        let api = ArrApi::new(server.kind, &server.url, key, self.http.clone());
        let result = path_check::check(&api, &self.download_dir(), client_host).await;
        if result.status != PathStatus::Visible {
            warn!(url = %server.url, status = ?result.status, arr_path = %result.arr_path,
                "The arr may not see the download folder");
        }
        self.clients
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .entry(url_key(&server.url))
            .or_default()
            .path_check = Some(result.clone());
        Some(result)
    }

    /// Keep `check` as the saved application at `url`'s last path check (feature 049)
    pub fn keep_path_check(&self, url: &str, check: PathCheck) {
        self.clients
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .entry(url_key(url))
            .or_default()
            .path_check = Some(check);
    }

    /// Re-read every saved application (R4)
    pub async fn refresh_all_client_info(&self, port: u16, hosts: &[String]) {
        let settings = self.settings();
        for server in &settings.servers {
            self.refresh_client_info(server, port, hosts).await;
        }
    }

    /// Re-read every saved application now, then every 15 minutes
    pub fn spawn_category_refresh(
        self: &Arc<Self>,
        port: u16,
        hosts: Vec<String>,
    ) -> tokio::task::JoinHandle<()> {
        let service = Arc::downgrade(self);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(clients::CATEGORY_REFRESH);
            loop {
                ticker.tick().await;
                let Some(service) = service.upgrade() else {
                    return;
                };
                service.refresh_all_client_info(port, &hosts).await;
            }
        })
    }

    /// Held while a discovery runs (feature 018)
    pub fn discovery_lock(&self) -> &Mutex<()> {
        &self.discovery
    }

    /// The provider each category's releases are added to (feature 071): category name
    /// to provider name. A category left out goes to the default provider. Names are
    /// matched without regard to case, spaces or slashes around them.
    pub fn with_category_providers(mut self, providers: HashMap<String, String>) -> Self {
        self.category_providers = providers
            .into_iter()
            .map(|(category, provider)| (category_key(&category), provider))
            .collect();
        self
    }

    /// Check releases before they reach Put.io (042), with `[precheck]` and the 009 rules
    pub fn with_precheck(mut self, config: PrecheckConfig, rules: RuleSet) -> Self {
        self.precheck = Some(Prechecker::new(config, rules));
        self
    }

    /// How long the blocklist keeps looking for an item missing from the *arr's queue
    pub fn with_not_found_window(mut self, window: Duration) -> Self {
        self.not_found_window = window;
        self
    }

    /// The resolved `[arr]` settings
    pub fn settings(&self) -> Arc<ArrSettings> {
        self.settings
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Use new `[arr]` settings from now on. Tracked items, refreshes and downloads carry
    /// on; only the next request sees the change.
    pub fn apply(&self, settings: ArrSettings) {
        *self.settings.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(settings);
    }

    /// The local target directory
    pub fn target(&self) -> &Path {
        &self.target
    }

    /// Last contact per *arr app
    pub fn contacts(&self) -> &Contacts {
        &self.contacts
    }

    /// The reqwest client for *arr API calls
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// The download folder the *arr apps see in `session-get`
    pub fn download_dir(&self) -> String {
        view::download_dir(&self.target, "")
    }

    /// The magnets held before Put.io (043), the oldest first, each with its item's name
    pub async fn held(&self) -> Result<Vec<(String, Held)>, ArrError> {
        let names: HashMap<String, String> =
            self.db.arr().held_names().await?.into_iter().collect();
        Ok(self
            .db
            .held()
            .list()
            .await?
            .into_iter()
            .filter_map(|h| Some((names.get(&h.hash)?.clone(), h)))
            .collect())
    }

    /// Number of items in each state
    pub async fn counts(&self) -> Result<Vec<(ArrState, i64)>, ArrError> {
        Ok(self.db.arr().counts_by_state().await?)
    }

    /// The category a `download-dir` names: the path below the target directory
    fn category_for(&self, download_dir: Option<&str>) -> Result<String, ArrError> {
        let Some(dir) = download_dir.map(str::trim).filter(|d| !d.is_empty()) else {
            return Ok(String::new());
        };
        let target = self.download_dir();
        let outside = || ArrError::OutsideTarget(target.clone());
        let dir = dir.trim_end_matches('/');
        let rest = if dir == target {
            ""
        } else {
            dir.strip_prefix(&format!("{}/", target))
                .ok_or_else(outside)?
        };
        normalize_arr_category(rest).ok_or_else(outside)
    }

    /// Add a release. Duplicates (by info hash) don't reach Put.io.
    pub async fn add(
        &self,
        source: AddSource,
        download_dir: Option<&str>,
    ) -> Result<AddOutcome, ArrError> {
        let category = self.category_for(download_dir)?;
        let deadline = Instant::now() + ADD_BUDGET;
        let ((hash, name, payload), source) = match source {
            AddSource::Magnet(magnet) => (magnet_payload(magnet)?, PrecheckSource::Magnet),
            AddSource::Url(url) if url.starts_with("magnet:") => {
                (magnet_payload(url)?, PrecheckSource::Magnet)
            }
            AddSource::Url(url) => match fetch::fetch(&self.fetch_http, &url, deadline).await {
                Ok(Fetched::Torrent(bytes)) => (torrent_payload(bytes)?, PrecheckSource::Url),
                Ok(Fetched::Magnet(magnet)) => (magnet_payload(magnet)?, PrecheckSource::Magnet),
                Err(_) => return Err(ArrError::InvalidTorrent),
            },
            AddSource::Metainfo(bytes) => (torrent_payload(bytes)?, PrecheckSource::Torrent),
        };

        let _guard = self.add_lock.lock().await;
        let repo = self.db.arr();
        if let Some(existing) = repo.get_by_hash(&hash).await? {
            debug!(hash = %hash, "arr item already tracked");
            return Ok(AddOutcome::Duplicate(existing));
        }

        let checked = self
            .precheck(
                &payload,
                &hash,
                name.as_deref(),
                &category,
                source,
                deadline,
            )
            .await;
        let checked = match checked {
            Some(Checked {
                outcome: Outcome::Rejected(meta, reason),
                policy,
                lookup,
                cache,
            }) => {
                let release = Release {
                    hash: &hash,
                    name,
                    category: &category,
                    source,
                    lookup,
                    cache: cache.as_deref(),
                };
                return self.reject(release, meta, reason, &policy).await;
            }
            other => other,
        };
        if let (Some(checked), Payload::Magnet(magnet)) = (&checked, &payload) {
            if matches!(checked.outcome, Outcome::Unknown { .. }) && self.holding() {
                let release = Release {
                    hash: &hash,
                    name,
                    category: &category,
                    source,
                    lookup: checked.lookup,
                    cache: None,
                };
                return self.hold(release, magnet).await;
            }
        }

        let transfer = self.send_to_putio(&hash, &category, payload).await?;

        let name = name
            .or_else(|| real_name(&transfer.name).map(str::to_string))
            .unwrap_or_else(|| hash.clone());
        repo.insert(&NewArrItem {
            hash: &hash,
            name: &name,
            category: &category,
            transfer_id: Some(transfer.id.clone()),
            putio_status: &transfer.status,
            total_size: transfer.size.unwrap_or(0),
        })
        .await?;
        info!(hash = %hash, name = %name, transfer_id = transfer.id.log(), "arr item added");
        if let Some(checked) = checked {
            // A magnet missed in the caches waits for its check on Put.io
            let (state, total) = match &checked.outcome {
                Outcome::Passed(meta) => (
                    Some(CheckState::Passed),
                    meta.as_ref().map_or(0, Metainfo::total_size),
                ),
                _ => (None, 0),
            };
            self.record_check(&NewCheck {
                hash: Some(&hash),
                name: &name,
                source: source.as_str(),
                category: Some(&category),
                stage: Stage::Before.as_str(),
                state,
                lookup: checked.lookup,
                lookup_cache: checked.cache.as_deref(),
                transfer_id: Some(transfer.id),
                total_size: total as i64,
                ..NewCheck::default()
            })
            .await;
        }
        self.update_gauge().await;

        let item = repo
            .get_by_hash(&hash)
            .await?
            .ok_or_else(|| ArrError::Internal("added item missing".to_string()))?;
        Ok(AddOutcome::Added(item))
    }

    /// Create the transfer: in the category's folder at the provider, or, where the
    /// provider keeps no folders (feature 071), as it is. The category then only decides
    /// the folder on disk (`move_to_local`).
    async fn send_to_putio(
        &self,
        hash: &str,
        category: &str,
        payload: Payload,
    ) -> Result<putio_sync_client::Transfer, ArrError> {
        // A new transfer goes to the provider named for its category, else to the
        // default one (feature 071)
        let to = match self.category_providers.get(&category_key(category)) {
            Some(name) => putio_sync_client::named(&self.client, name)
                .map_err(|e| ArrError::Refused(e.to_string()))?,
            None => putio_sync_client::default_of(&self.client),
        };
        let parent = if to.capabilities().save_into_folder {
            Some(self.cached_category_folder(category).await?.into())
        } else {
            None
        };
        let added = match payload {
            Payload::Magnet(magnet) => to.add_transfer(NewTransfer::link(&magnet, parent)).await,
            Payload::Torrent(bytes) => {
                let filename = format!("{}.torrent", hash);
                to.add_transfer(NewTransfer::torrent(&filename, bytes, parent))
                    .await
            }
        };
        added.map_err(|e| {
            // The folder may be gone: look it up again next time
            self.category_folders
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(category);
            ArrError::Refused(error_chain(&e))
        })
    }

    /// [`Self::category_folder`], remembered for [`CATEGORY_FOLDER_TTL`]
    async fn cached_category_folder(&self, category: &str) -> Result<i64, ArrError> {
        let known = self
            .category_folders
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(category)
            .filter(|(_, at)| at.elapsed() < CATEGORY_FOLDER_TTL)
            .map(|(id, _)| *id);
        if let Some(id) = known {
            return Ok(id);
        }
        let id = self.category_folder(category).await?;
        self.category_folders
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(category.to_string(), (id, Instant::now()));
        Ok(id)
    }

    /// Whether a magnet missed in the caches is held and asked about again (043)
    fn holding(&self) -> bool {
        self.precheck.as_ref().is_some_and(|p| p.config().holding())
    }

    /// Hold a magnet no cache had: listed as queued with no Put.io transfer until a later
    /// ask finds its file list or the hold runs out (043 US1)
    async fn hold(&self, release: Release<'_>, magnet: &str) -> Result<AddOutcome, ArrError> {
        let Release {
            hash,
            name,
            category,
            source,
            lookup,
            ..
        } = release;
        let config = self
            .precheck
            .as_ref()
            .map(Prechecker::config)
            .ok_or_else(|| ArrError::Internal("hold without precheck".to_string()))?;
        let name = name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| hash.to_string());
        let repo = self.db.arr();
        repo.insert(&NewArrItem {
            hash,
            name: &name,
            category,
            transfer_id: None,
            putio_status: HELD,
            total_size: 0,
        })
        .await?;
        let check_id = self
            .record_check(&NewCheck {
                hash: Some(hash),
                name: &name,
                source: source.as_str(),
                category: Some(category),
                stage: Stage::Before.as_str(),
                lookup,
                ..NewCheck::default()
            })
            .await;
        let now = unix_now();
        let until = now + config.hold_magnet_secs as i64;
        let held = self.db.held();
        held.insert(&NewHeld {
            hash,
            magnet,
            source: source.as_str(),
            category: Some(category),
            watch_folder: None,
            check_id,
            last_lookup: lookup,
            held_at: now,
            next_at: (now + config.hold_retry_secs as i64).min(until),
            until_at: until,
        })
        .await?;
        info!(
            hash,
            name = %name,
            lookup = lookup.unwrap_or(""),
            hold_secs = config.hold_magnet_secs,
            "Magnet held until a cache has its file list"
        );
        self.update_held_gauge().await;
        self.update_gauge().await;

        let item = repo
            .get_by_hash(hash)
            .await?
            .ok_or_else(|| ArrError::Internal("held item missing".to_string()))?;
        Ok(AddOutcome::Added(item))
    }

    /// Ask the caches again about each held magnet that is due at `now` (Unix seconds),
    /// the longest-waiting first, one at a time. Each ends the hold or schedules the
    /// next ask.
    pub async fn release_held(&self, now: i64) {
        let due = match self.db.held().due(now, HOLD_BATCH).await {
            Ok(due) => due,
            Err(e) => {
                warn!(error = %e, "Failed to list held magnets");
                return;
            }
        };
        if due.is_empty() {
            return;
        }
        for held in &due {
            if let Err(e) = self.release_one(held, now).await {
                warn!(hash = %held.hash, error = %e, "Failed to release held magnet");
            }
        }
        self.update_held_gauge().await;
        self.update_gauge().await;
    }

    /// One held magnet's turn
    async fn release_one(&self, held: &Held, now: i64) -> Result<(), ArrError> {
        let Some(item) = self.held_item(&held.hash).await? else {
            self.db.held().delete(&held.hash).await?;
            return Ok(());
        };
        let source = PrecheckSource::ALL
            .iter()
            .copied()
            .find(|s| s.as_str() == held.source)
            .unwrap_or(PrecheckSource::Magnet);
        let category = held.category.clone().unwrap_or_default();
        let checker = self.precheck.as_ref().and_then(|p| {
            let policy = p.policy(&category, Key::Category(&category));
            policy.enabled.then_some((p, policy))
        });
        // The check is off for the category now: send it on as it is (FR-013)
        let Some((precheck, policy)) = checker else {
            return self.end_hold(held, &item, HoldEnd::Unchecked, now).await;
        };
        let config = precheck.config();
        if !config.holding() {
            return self.end_hold(held, &item, HoldEnd::RanOut, now).await;
        }

        let limit = Duration::from_secs(config.lookup_timeout_secs);
        match precheck.lookup(&held.hash, limit).await {
            Lookup::Found { meta, cache } => match precheck.check_meta(meta, &policy, source) {
                Outcome::Passed(meta) => {
                    let total = meta.as_ref().map_or(0, Metainfo::total_size) as i64;
                    let end = HoldEnd::Found { cache, total };
                    self.end_hold(held, &item, end, now).await
                }
                Outcome::Rejected(meta, reason) => {
                    self.reject_held(held, &item, source, meta, reason, &policy, cache, now)
                        .await
                }
                Outcome::Unknown { .. } => Ok(()),
            },
            Lookup::Missed(_) if now >= held.until_at => {
                self.end_hold(held, &item, HoldEnd::RanOut, now).await
            }
            Lookup::Missed(missed) => {
                let next = (now + config.hold_retry_secs as i64).min(held.until_at);
                debug!(hash = %held.hash, lookup = missed.as_str(), next, "Held magnet still missing");
                self.db
                    .held()
                    .reschedule(&held.hash, next, missed.as_str())
                    .await?;
                Ok(())
            }
        }
    }

    /// The item of a held magnet, while it is still held
    async fn held_item(&self, hash: &str) -> Result<Option<ArrItem>, ArrError> {
        let item = self.db.arr().get_by_hash(hash).await?;
        Ok(item.filter(is_held))
    }

    /// Send a held magnet to Put.io and settle its check. A refused add fails the item
    /// with Put.io's message.
    async fn end_hold(
        &self,
        held: &Held,
        item: &ArrItem,
        end: HoldEnd,
        now: i64,
    ) -> Result<(), ArrError> {
        // Removing a held item takes the same lock, so neither runs half-way
        let _guard = self.add_lock.lock().await;
        if self.held_item(&held.hash).await?.is_none() {
            self.db.held().delete(&held.hash).await?;
            return Ok(());
        }
        let category = held.category.as_deref().unwrap_or("");
        let payload = Payload::Magnet(held.magnet.clone());
        let repo = self.db.arr();
        let releases = self.db.releases();
        let result = match self.send_to_putio(&held.hash, category, payload).await {
            Ok(transfer) => {
                let progress = PutioProgress {
                    status: &transfer.status,
                    percent: 0,
                    eta: None,
                    size: transfer.size,
                };
                repo.set_transfer(&held.hash, transfer.id.clone(), &progress)
                    .await?;
                let settle = |state, lookup, cache, total, reason| HeldSettle {
                    state,
                    lookup,
                    lookup_cache: cache,
                    total_size: total,
                    reason,
                    transfer_id: Some(transfer.id.clone()),
                };
                let (result, settled) = match &end {
                    HoldEnd::Found { cache, total } => {
                        let found = settle(
                            CheckState::Passed,
                            Some("found"),
                            Some(cache.as_str()),
                            *total,
                            None,
                        );
                        (HoldResult::FoundPassed, Some(found))
                    }
                    HoldEnd::Unchecked => {
                        let off = settle(CheckState::Passed, None, None, 0, Some("unchecked"));
                        (HoldResult::Unchecked, Some(off))
                    }
                    HoldEnd::RanOut => (HoldResult::RanOut, None),
                };
                if let Some(id) = held.check_id {
                    let written = match settled {
                        Some(settle) => releases.settle_held(id, &settle).await,
                        // Checked on Put.io once its files are there (042 US3)
                        None => releases.set_check_transfer(id, transfer.id.clone()).await,
                    };
                    if let Err(e) = written {
                        warn!(hash = %held.hash, error = %e, "Failed to settle held release check");
                    }
                }
                if let (HoldEnd::RanOut, Some(precheck)) = (&end, &self.precheck) {
                    let lookup = held.last_lookup.as_deref().unwrap_or("");
                    precheck.unknown(&held.hash, &item.name, PrecheckSource::Magnet, lookup);
                }
                info!(
                    hash = %held.hash,
                    name = %item.name,
                    transfer_id = transfer.id.log(),
                    result = result.as_str(),
                    attempts = held.attempts,
                    "Held magnet sent to Put.io"
                );
                result
            }
            Err(e) => {
                let message = e.to_string();
                repo.set_state(&held.hash, ArrState::Failed, Some(&message), false)
                    .await?;
                if let Err(e) = releases
                    .resolve_pending_by_hash(&held.hash, "putio_refused")
                    .await
                {
                    warn!(hash = %held.hash, error = %e, "Failed to settle held release check");
                }
                warn!(hash = %held.hash, name = %item.name, error = %message, "arr item failed");
                match end {
                    HoldEnd::Found { .. } => HoldResult::FoundPassed,
                    HoldEnd::Unchecked => HoldResult::Unchecked,
                    HoldEnd::RanOut => HoldResult::RanOut,
                }
            }
        };
        self.db
            .held()
            .finish(&held.hash, result.as_str(), now)
            .await?;
        precheck_metrics::hold_ended(result, held_for(held, now));
        Ok(())
    }

    /// A later ask found a file list that fails the check: fail the item as an add would
    /// have (042 reject), with no Put.io call
    #[allow(clippy::too_many_arguments)]
    async fn reject_held(
        &self,
        held: &Held,
        item: &ArrItem,
        source: PrecheckSource,
        meta: Option<Metainfo>,
        reason: Reason,
        policy: &Policy,
        cache: String,
        now: i64,
    ) -> Result<(), ArrError> {
        let _guard = self.add_lock.lock().await;
        if self.held_item(&held.hash).await?.is_none() {
            self.db.held().delete(&held.hash).await?;
            return Ok(());
        }
        let category = held.category.as_deref().unwrap_or("");
        let total = meta.as_ref().map_or(0, Metainfo::total_size) as i64;
        let message = reason.message(Stage::Before);
        let blocklist = self.blocklist_server(category).is_some();
        self.db
            .arr()
            .set_state(&held.hash, ArrState::Failed, Some(&message), blocklist)
            .await?;
        if let Some(id) = held.check_id {
            let settle = HeldSettle {
                state: CheckState::Rejected,
                lookup: Some("found"),
                lookup_cache: Some(&cache),
                total_size: total,
                reason: Some(reason.key()),
                transfer_id: None,
            };
            if let Err(e) = self.db.releases().settle_held(id, &settle).await {
                warn!(hash = %held.hash, error = %e, "Failed to settle held release check");
            }
        }
        let release = Release {
            hash: &held.hash,
            name: Some(item.name.clone()),
            category,
            source,
            lookup: None,
            cache: None,
        };
        self.record_report(
            &release,
            &item.name,
            held.check_id,
            meta.as_ref(),
            &reason,
            policy,
        )
        .await;
        warn!(hash = %held.hash, name = %item.name, error = %message, "arr item failed");
        let result = HoldResult::FoundRejected;
        self.db
            .held()
            .finish(&held.hash, result.as_str(), now)
            .await?;
        precheck_metrics::hold_ended(result, held_for(held, now));
        Ok(())
    }

    /// Set the held magnets gauge
    async fn update_held_gauge(&self) {
        match self.db.held().count().await {
            Ok(n) => precheck_metrics::set_held(n),
            Err(e) => debug!(error = %e, "Failed to count held magnets"),
        }
    }

    /// Check a release before Put.io. A magnet is looked up in the caches with the time
    /// left before `deadline`. `None` when the check is off for the category.
    async fn precheck(
        &self,
        payload: &Payload,
        hash: &str,
        name: Option<&str>,
        category: &str,
        source: PrecheckSource,
        deadline: Instant,
    ) -> Option<Checked> {
        let precheck = self.precheck.as_ref()?;
        let policy = precheck.policy(category, Key::Category(category));
        if !policy.enabled {
            return None;
        }
        let (outcome, lookup, cache) = match payload {
            Payload::Torrent(bytes) => (precheck.check(bytes, &policy, source), None, None),
            Payload::Magnet(_) => {
                let mut left = deadline.saturating_duration_since(Instant::now());
                let holding = precheck.config().holding();
                if holding {
                    // A miss is held and asked again, so the first ask is short (043 US2)
                    left = left.min(Duration::from_secs(precheck.config().first_lookup_secs));
                }
                let found = precheck.lookup(hash, left).await;
                let result = found.as_str();
                match found {
                    Lookup::Found { meta, cache } => (
                        precheck.check_meta(meta, &policy, source),
                        Some(result),
                        Some(cache),
                    ),
                    Lookup::Missed(missed) => {
                        if !holding {
                            precheck.unknown(hash, name.unwrap_or(hash), source, missed.as_str());
                        }
                        let outcome = Outcome::Unknown {
                            hash: hash.to_string(),
                            name: name.map(str::to_string),
                        };
                        (outcome, Some(result), None)
                    }
                }
            }
        };
        Some(Checked {
            outcome,
            policy,
            lookup,
            cache,
        })
    }

    /// A release that failed the check: listed as failed with no Put.io transfer, and
    /// blocklisted like any failed item (042 research R7)
    async fn reject(
        &self,
        release: Release<'_>,
        meta: Option<Metainfo>,
        reason: Reason,
        policy: &Policy,
    ) -> Result<AddOutcome, ArrError> {
        let Release {
            hash,
            name,
            category,
            source,
            lookup,
            cache,
        } = release;
        let name = name
            .or_else(|| meta.as_ref().map(|m| m.name.clone()))
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| hash.to_string());
        let total = meta.as_ref().map_or(0, Metainfo::total_size) as i64;
        let message = reason.message(Stage::Before);

        let repo = self.db.arr();
        repo.insert(&NewArrItem {
            hash,
            name: &name,
            category,
            transfer_id: None,
            putio_status: "",
            total_size: total,
        })
        .await?;
        let blocklist = self.blocklist_server(category).is_some();
        repo.set_state(hash, ArrState::Failed, Some(&message), blocklist)
            .await?;

        let check_id = self
            .record_check(&NewCheck {
                hash: Some(hash),
                name: &name,
                source: source.as_str(),
                category: Some(category),
                stage: Stage::Before.as_str(),
                state: Some(CheckState::Rejected),
                lookup,
                lookup_cache: cache,
                total_size: total,
                reason: Some(reason.key()),
                ..NewCheck::default()
            })
            .await;
        let release = Release {
            hash,
            name: None,
            category,
            source,
            lookup,
            cache,
        };
        self.record_report(&release, &name, check_id, meta.as_ref(), &reason, policy)
            .await;
        warn!(hash, name = %name, error = %message, "arr item failed");
        self.update_gauge().await;

        let item = repo
            .get_by_hash(hash)
            .await?
            .ok_or_else(|| ArrError::Internal("added item missing".to_string()))?;
        Ok(AddOutcome::Added(item))
    }

    /// Write the `release_reports` row of a rejection. A failure is logged.
    async fn record_report(
        &self,
        release: &Release<'_>,
        name: &str,
        check_id: Option<i64>,
        meta: Option<&Metainfo>,
        reason: &Reason,
        policy: &Policy,
    ) {
        let hash = release.hash;
        let traits = meta.map(|m| Traits::of(m, policy));
        let types = traits.as_ref().map_or("[]".to_string(), Traits::types_json);
        let hosts = traits
            .as_ref()
            .map_or("[]".to_string(), Traits::tracker_hosts_json);
        let report = NewReport {
            kind: ReportKind::Rejected,
            check_id,
            arr_hash: Some(hash),
            source: Some(release.source.as_str()),
            category: Some(release.category),
            stage: Some(Stage::Before.as_str()),
            name,
            hash: Some(hash),
            total_size: Some(meta.map_or(0, Metainfo::total_size) as i64),
            file_count: traits.as_ref().map(|t| t.file_count as i64),
            types: &types,
            largest_wanted: traits.as_ref().map(|t| t.largest_wanted as i64),
            min_size: Some(policy.min_size as i64),
            tracker_hosts: &hosts,
            is_private: meta.is_some_and(|m| m.private),
            reason: Some(reason.key()),
            ..NewReport::default()
        };
        if let Err(e) = self.db.releases().insert_report(&report).await {
            warn!(hash, error = %e, "Failed to record release report");
        }
    }

    /// Write a `release_checks` row. A failure is logged: the add goes on.
    async fn record_check(&self, check: &NewCheck<'_>) -> Option<i64> {
        match self.db.releases().insert_check(check).await {
            Ok(id) => Some(id),
            Err(e) => {
                warn!(hash = ?check.hash, error = %e, "Failed to record release check");
                None
            }
        }
    }

    /// The Put.io folder id for a category, creating missing segments under the root
    async fn category_folder(&self, category: &str) -> Result<i64, ArrError> {
        let refused = |e: putio_sync_client::ClientError| ArrError::Refused(error_chain(&e));
        let mut parent = 0;
        for segment in category.split('/').filter(|s| !s.is_empty()) {
            let listing = self
                .client
                .list_files(parent.into())
                .await
                .map_err(refused)?;
            let existing = listing
                .files
                .iter()
                .find(|f| f.file_type == "FOLDER" && f.name == segment)
                .map(|f| f.id.putio())
                .transpose()
                .map_err(refused)?;
            parent = match existing {
                Some(id) => id,
                None => {
                    info!(
                        folder = segment,
                        parent, "Creating Put.io folder for arr category"
                    );
                    // Making a folder is Put.io's own
                    putio_for(&self.client, Feature::Folders)
                        .map_err(refused)?
                        .create_folder(segment, parent)
                        .await
                        .map_err(refused)?
                        .id
                        .putio()
                        .map_err(refused)?
                }
            };
        }
        Ok(parent)
    }

    /// Refresh from Put.io when the last refresh is older than [`REFRESH_INTERVAL`]
    pub async fn refresh_if_stale(&self) {
        {
            let mut last = self.last_refresh.lock().await;
            if last.is_some_and(|t| t.elapsed() < REFRESH_INTERVAL) {
                return;
            }
            self.refresh_states().await;
            *last = Some(Instant::now());
        }
        self.process_blocklist().await;
    }

    /// Refresh from Put.io now
    pub async fn refresh(&self) {
        {
            let mut last = self.last_refresh.lock().await;
            self.refresh_states().await;
            *last = Some(Instant::now());
        }
        self.process_blocklist().await;
    }

    /// Move each item along the state machine (data-model "State machine")
    async fn refresh_states(&self) {
        let repo = self.db.arr();
        let items = match repo.list().await {
            Ok(items) => items,
            Err(e) => {
                warn!(error = %e, "Failed to list arr items");
                return;
            }
        };

        let needs_putio = items.iter().any(follows_putio);
        if needs_putio {
            match self.client.list_transfers().await {
                Ok(listing) => {
                    let transfers: HashMap<RemoteId, _> =
                        listing.into_iter().map(|t| (t.id.clone(), t)).collect();
                    let pending = self.pending_checks().await;
                    for item in items.iter().filter(|i| follows_putio(i)) {
                        let check = item.transfer_id.as_ref().and_then(|id| pending.get(id));
                        if let Err(e) = self.follow_transfer(item, &transfers, check).await {
                            warn!(hash = %item.hash, error = %e, "Failed to update arr item");
                        }
                    }
                }
                // Keep every state as it was; the next poll tries again
                Err(e) => warn!(error = %error_chain(&e), "Failed to list Put.io transfers"),
            }
        }

        // Items that just became local are checked too: their files may already be on disk
        if let Ok(items) = repo.list().await {
            for item in items.iter().filter(|i| i.state == ArrState::Local) {
                if let Err(e) = self.check_local(item).await {
                    warn!(hash = %item.hash, error = %e, "Failed to check arr item files");
                }
            }
        }
        self.update_gauge().await;
    }

    /// Checks waiting for Put.io, by transfer id. One query when there are none.
    async fn pending_checks(&self) -> HashMap<RemoteId, PendingCheck> {
        let releases = self.db.releases();
        let pending = match releases.has_pending().await {
            Ok(false) => return HashMap::new(),
            Ok(true) => releases.pending_checks().await,
            Err(e) => Err(e),
        };
        match pending {
            Ok(checks) => checks
                .into_iter()
                .filter_map(|c| Some((c.transfer_id.clone()?, c)))
                .collect(),
            Err(e) => {
                warn!(error = %e, "Failed to list pending release checks");
                HashMap::new()
            }
        }
    }

    /// Follow one item's Put.io transfer. `check` is its release check still waiting for
    /// Put.io, when it is a magnet fallback (042 US3).
    async fn follow_transfer(
        &self,
        item: &ArrItem,
        transfers: &HashMap<RemoteId, putio_sync_client::Transfer>,
        check: Option<&PendingCheck>,
    ) -> Result<(), ArrError> {
        let repo = self.db.arr();
        let asked;
        let transfer = match item.transfer_id.clone() {
            Some(id) => match transfers.get(&id) {
                Some(transfer) => Some(transfer),
                // Missing from the list: asked for on its own before it counts as gone,
                // since a provider that did not answer is left out of the list (071)
                None => match self.client.transfer(id).await {
                    Ok(found) => {
                        asked = found;
                        Some(&asked)
                    }
                    Err(e) if e.is_not_found() => None,
                    Err(e) => {
                        debug!(hash = %item.hash, error = %e, "Transfer not listed and not reachable; checked again next poll");
                        return Ok(());
                    }
                },
            },
            None => None,
        };
        let Some(transfer) = transfer else {
            if let Some(check) = check {
                self.check_gone(item, check).await;
            }
            if item.state == ArrState::Putio {
                self.fail(item, "transfer no longer on Put.io").await?;
            }
            return Ok(());
        };

        // Added as a bare magnet: named by its hash until Put.io has the torrent's name
        if !has_real_name(item) {
            if let Some(name) = real_name(&transfer.name) {
                info!(hash = %item.hash, name, "arr item named from Put.io");
                repo.set_name(&item.hash, name).await?;
            }
        }

        if item.state == ArrState::Failed {
            if transfer.status == "ERROR" {
                return Ok(());
            }
            // A retried transfer is back on Put.io
            info!(hash = %item.hash, name = %item.name, "arr item recovered on Put.io");
            repo.set_state(&item.hash, ArrState::Putio, None, false)
                .await?;
        }

        repo.update_putio(
            &item.hash,
            &PutioProgress {
                status: &transfer.status,
                percent: i64::from(transfer.percent_done.unwrap_or(0)),
                eta: transfer.estimated_time,
                size: transfer.size.filter(|s| *s > 0),
            },
        )
        .await?;

        if transfer.status == "ERROR" {
            if let Some(check) = check {
                self.check_gone(item, check).await;
            }
            let reason = transfer
                .error_message
                .clone()
                .filter(|m| !m.trim().is_empty())
                .unwrap_or_else(|| "Put.io transfer failed".to_string());
            return self.fail(item, &reason).await;
        }
        if let Some(check) = check.filter(|_| putio::is_gone(transfer)) {
            self.check_gone(item, check).await;
            return self.fail(item, "transfer cancelled on Put.io").await;
        }

        match transfer.file_id.clone() {
            Some(file_id) if putio::is_finished(transfer) => {
                if let Some(check) = check {
                    if !self
                        .check_on_putio(item, transfer, file_id.clone(), check)
                        .await?
                    {
                        return Ok(());
                    }
                }
                self.move_to_local(item, file_id).await
            }
            _ => Ok(()),
        }
    }

    /// Check a magnet fallback's files now that Put.io has them, before any reach the NAS
    /// (042 US3). True when the item goes on to the NAS; false when it was rejected, or
    /// when its files couldn't be listed or deleted and the next pass tries again.
    async fn check_on_putio(
        &self,
        item: &ArrItem,
        transfer: &putio_sync_client::Transfer,
        file_id: impl Into<RemoteId>,
        check: &PendingCheck,
    ) -> Result<bool, ArrError> {
        let file_id: RemoteId = file_id.into();
        let releases = self.db.releases();
        let putio_bytes = putio::putio_bytes(transfer);
        let policy = self
            .precheck
            .as_ref()
            .map(|p| (p, p.policy(&item.category, Key::Category(&item.category))))
            .filter(|(_, policy)| policy.enabled);
        // The check was turned off since the add: let it through
        let Some((precheck, policy)) = policy else {
            releases
                .resolve_check(check.id, CheckState::Passed, None, putio_bytes)
                .await?;
            return Ok(true);
        };

        let hash = check.hash.as_deref().unwrap_or(&item.hash);
        let source = PrecheckSource::Magnet;
        let judged = precheck
            .judge_on_putio(
                &self.client,
                hash,
                &item.name,
                transfer,
                &file_id,
                &policy,
                source,
            )
            .await;
        match judged {
            OnPutio::Retry => Ok(false),
            OnPutio::Rejected { meta, reason } => {
                releases
                    .resolve_check(
                        check.id,
                        CheckState::Rejected,
                        Some(reason.key()),
                        putio_bytes,
                    )
                    .await?;
                let total = meta.as_ref().map_or(0, Metainfo::total_size) as i64;
                let traits = meta.as_ref().map(|m| Traits::of(m, &policy));
                let types = traits.as_ref().map_or("[]".to_string(), Traits::types_json);
                let report = NewReport {
                    kind: ReportKind::Rejected,
                    check_id: Some(check.id),
                    arr_hash: Some(&item.hash),
                    file_id: Some(file_id),
                    transfer_id: Some(transfer.id.clone()),
                    source: Some(source.as_str()),
                    category: Some(&item.category),
                    stage: Some(Stage::Putio.as_str()),
                    name: &item.name,
                    hash: Some(hash),
                    total_size: Some(total),
                    file_count: traits.as_ref().map(|t| t.file_count as i64),
                    types: &types,
                    largest_wanted: traits.as_ref().map(|t| t.largest_wanted as i64),
                    min_size: Some(policy.min_size as i64),
                    reason: Some(reason.key()),
                    ..NewReport::default()
                };
                if let Err(e) = releases.insert_report(&report).await {
                    warn!(hash, error = %e, "Failed to record release report");
                }
                self.fail(item, &reason.message(Stage::Putio)).await?;
                Ok(false)
            }
            OnPutio::Passed => {
                releases
                    .resolve_check(check.id, CheckState::Passed, None, putio_bytes)
                    .await?;
                Ok(true)
            }
        }
    }

    /// Settle a fallback's check whose transfer can't be checked any more: rejected as
    /// `gone`, which no stat counts as fake
    async fn check_gone(&self, item: &ArrItem, check: &PendingCheck) {
        let releases = self.db.releases();
        match releases
            .resolve_check(check.id, CheckState::Rejected, Some(Reason::Gone.key()), 0)
            .await
        {
            Ok(_) => info!(
                hash = %item.hash,
                name = %item.name,
                "Release check on Put.io dropped: the transfer is gone"
            ),
            Err(e) => warn!(hash = %item.hash, error = %e, "Failed to resolve release check"),
        }
    }

    /// Queue a finished transfer's files and record which ones the item waits for
    async fn move_to_local(
        &self,
        item: &ArrItem,
        file_id: impl Into<RemoteId>,
    ) -> Result<(), ArrError> {
        let file_id: RemoteId = file_id.into();
        // A category folder at the provider already puts the files under the category on
        // disk. Without one, the category is given as the folder to download into.
        let in_category_folder = putio_sync_client::owner(&self.client, &file_id)
            .is_ok_and(|holder| holder.capabilities().save_into_folder);
        let queued = if in_category_folder {
            self.downloads
                .enqueue_tree_report(file_id.clone(), true)
                .await
        } else {
            self.downloads
                .enqueue_tree_under(file_id.clone(), &item.category)
                .await
        };
        let report = match queued {
            Ok(report) => report,
            Err(DownloadError::ClientError(e)) if e.is_not_found() => {
                return self.settle_gone(item, file_id).await;
            }
            Err(e) => {
                // Stays on Put.io; the next refresh tries again
                warn!(hash = %item.hash, error = %e, "Failed to queue arr item files");
                return Ok(());
            }
        };
        if report
            .files
            .iter()
            .any(|f| f.decision == TreeDecision::Failed)
        {
            warn!(hash = %item.hash, "Some arr item files could not be queued; retrying later");
            return Ok(());
        }

        let accepted: Vec<(RemoteId, i64)> = report
            .files
            .iter()
            .filter(|f| f.decision.accepted())
            .map(|f| (f.file_id.clone(), f.size))
            .collect();
        if accepted.is_empty() {
            let mut blocked: Vec<String> = report
                .files
                .iter()
                .filter_map(|f| match &f.decision {
                    TreeDecision::Blocked(ext) if !ext.is_empty() => Some(format!(".{}", ext)),
                    _ => None,
                })
                .collect();
            blocked.sort();
            blocked.dedup();
            let reason = if blocked.is_empty() {
                "no files to import".to_string()
            } else {
                format!(
                    "no files to import: blocked extensions {}",
                    blocked.join(", ")
                )
            };
            return self.fail(item, &reason).await;
        }

        let output_name = report.root_name.unwrap_or_else(|| item.name.clone());
        self.db
            .arr()
            .set_local(&item.hash, file_id, &output_name, &accepted)
            .await?;
        info!(
            hash = %item.hash,
            name = %output_name,
            files = accepted.len(),
            "arr item on Put.io is complete; downloading"
        );
        Ok(())
    }

    /// The finished transfer's file is gone from Put.io, so asking again can't help. When
    /// it was already downloaded (the folder sync took it first), the item waits for that
    /// download, which `check_local` finds complete. Otherwise the item fails, without a
    /// blocklist: the release itself was fine.
    async fn settle_gone(&self, item: &ArrItem, file_id: RemoteId) -> Result<(), ArrError> {
        let repo = self.db.arr();
        let downloaded = self
            .db
            .downloads()
            .find_by_file_id(file_id.clone())
            .await?
            .filter(|d| d.status == DownloadStatus::Completed.to_string());
        let Some(download) = downloaded else {
            let reason = "files gone from Put.io";
            repo.set_state(&item.hash, ArrState::Failed, Some(reason), false)
                .await?;
            warn!(hash = %item.hash, name = %item.name, error = reason, "arr item failed");
            return Ok(());
        };
        repo.set_local(
            &item.hash,
            file_id.clone(),
            &download.filename,
            &[(file_id, download.file_size)],
        )
        .await?;
        info!(
            hash = %item.hash,
            name = %download.filename,
            "arr item's file is gone from Put.io but was already downloaded"
        );
        Ok(())
    }

    async fn check_local(&self, item: &ArrItem) -> Result<(), ArrError> {
        let (_, all_done) = self.db.arr().local_progress(&item.hash).await?;
        if all_done {
            if let Some(step) = self.gated(item) {
                debug!(hash = %item.hash, step, "arr item held back by the pipeline");
                return Ok(());
            }
            self.db
                .arr()
                .set_state(&item.hash, ArrState::Done, None, false)
                .await?;
            info!(hash = %item.hash, name = %item.name, "arr item downloaded; ready to import");
        }
        Ok(())
    }

    async fn fail(&self, item: &ArrItem, reason: &str) -> Result<(), ArrError> {
        let blocklist = self.blocklist_server(&item.category).is_some();
        self.db
            .arr()
            .set_state(&item.hash, ArrState::Failed, Some(reason), blocklist)
            .await?;
        warn!(hash = %item.hash, name = %item.name, error = reason, "arr item failed");
        Ok(())
    }

    /// The operator flagged an item fake and asked to fail and blocklist it (042 US6): fail
    /// it with "flagged fake by the operator", delete its Put.io files, and queue the
    /// blocklist call for the next refresh. Under `dry_run` only the delete is logged and
    /// the item is left as it is. True when the blocklist was queued.
    pub async fn flag_fake(&self, hash: &str, dry_run: bool) -> Result<bool, ArrError> {
        let Some(item) = self
            .db
            .arr()
            .get_by_hash(&hash.to_ascii_lowercase())
            .await?
        else {
            return Ok(false);
        };
        if dry_run {
            info!(
                hash = %item.hash,
                name = %item.name,
                transfer_id = ?item.transfer_id,
                file_id = ?item.file_id,
                "Dry run: would fail an arr item flagged fake and delete it from Put.io"
            );
            return Ok(false);
        }
        self.fail(&item, FLAGGED_FAKE).await?;
        if let Some(file_id) = item.file_id {
            // Constitution IV deviation (plan.md Complexity Tracking): the operator asked
            info!(
                hash = %item.hash,
                name = %item.name,
                transfer_id = ?item.transfer_id,
                file_id = file_id.log(),
                "Deleting an arr item flagged fake from Put.io"
            );
            if let Err(e) = self.client.delete_files(vec![file_id]).await {
                warn!(hash = %item.hash, error = %error_chain(&e), "Failed to delete Put.io files");
            }
        }
        Ok(self.blocklist_server(&item.category).is_some())
    }

    /// The *arr API for a category, when one with an API key is configured
    /// The application whose putio-sync client has `category` (R4). Before the first read,
    /// a legacy typed category is used.
    pub(crate) fn blocklist_server(&self, category: &str) -> Option<ArrApi> {
        let settings = self.settings();
        let wanted = normalize_arr_category(category)?;
        let read = {
            let clients = self.clients.read().unwrap_or_else(|e| e.into_inner());
            settings.servers.iter().find(|s| {
                clients
                    .get(&url_key(&s.url))
                    .is_some_and(|i| i.categories.contains(&wanted))
            })
        };
        let Some(server) = read.or_else(|| settings.server_for(&wanted)) else {
            debug!(category = %wanted, "No application has this category; not blocklisted yet");
            return None;
        };
        let key = server.api_key.as_deref()?;
        Some(ArrApi::new(
            server.kind,
            &server.url,
            key,
            self.http.clone(),
        ))
    }

    /// The item whose Put.io folder or accepted files include `file_id` (feature 050)
    pub(crate) async fn item_for_file(
        &self,
        file_id: impl Into<RemoteId>,
    ) -> Option<putio_sync_db::ArrItem> {
        let file_id: RemoteId = file_id.into();
        match self.db.arr().get_by_file_id(file_id.clone()).await {
            Ok(item) => item,
            Err(e) => {
                warn!(file_id = file_id.log(), error = %e, "Failed to look up the arr item of a file");
                None
            }
        }
    }

    /// Ask the *arr to remove and blocklist each failed item still pending
    async fn process_blocklist(&self) {
        let Ok(_guard) = self.blocklist_lock.try_lock() else {
            return;
        };
        let items = match self.db.arr().list().await {
            Ok(items) => items,
            Err(e) => {
                warn!(error = %e, "Failed to list arr items");
                return;
            }
        };
        for item in items
            .iter()
            .filter(|i| i.blocklist == BlocklistState::Pending)
        {
            let Some(api) = self.blocklist_server(&item.category) else {
                continue;
            };
            let result = match api.find_queue_id(&item.hash).await {
                Ok(Some(queue_id)) => api
                    .remove_and_blocklist(queue_id)
                    .await
                    .map(|_| BlocklistOutcome::Ok),
                Ok(None) => {
                    // Not listed yet: look again on a later pass until the window passes
                    let mut since = self.not_found_since.lock().await;
                    let first = *since.entry(item.hash.clone()).or_insert_with(Instant::now);
                    if first.elapsed() < self.not_found_window {
                        debug!(hash = %item.hash, "arr item not in the queue yet");
                        continue;
                    }
                    Ok(BlocklistOutcome::NotFound)
                }
                Err(e) => Err(e),
            };
            self.not_found_since.lock().await.remove(&item.hash);
            let (state, attempts) = match result {
                Ok(outcome) => {
                    metrics::blocklist(outcome);
                    info!(hash = %item.hash, name = %item.name, outcome = ?outcome, "arr item blocklisted");
                    (BlocklistState::Done, item.blocklist_attempts)
                }
                Err(e) => {
                    metrics::blocklist(BlocklistOutcome::Error);
                    let attempts = item.blocklist_attempts + 1;
                    let state = if attempts >= MAX_BLOCKLIST_ATTEMPTS {
                        BlocklistState::GaveUp
                    } else {
                        BlocklistState::Pending
                    };
                    warn!(hash = %item.hash, attempts, error = %e, "arr blocklist call failed");
                    (state, attempts)
                }
            };
            if let Err(e) = self
                .db
                .arr()
                .set_blocklist(&item.hash, state, attempts)
                .await
            {
                warn!(hash = %item.hash, error = %e, "Failed to record blocklist state");
            }
        }
    }

    /// Items as Transmission torrents, all of them or those `ids` name
    pub async fn torrents(&self, ids: Option<&[ItemId]>) -> Result<Vec<Value>, ArrError> {
        Ok(self
            .snapshots(ids)
            .await?
            .iter()
            .map(|s| view::torrent(&s.item, &s.local, &self.target, s.gated))
            .collect())
    }

    /// Each item with its local progress, all of them or those `ids` name: what the
    /// Transmission and qBittorrent (067) views are built from
    pub async fn snapshots(&self, ids: Option<&[ItemId]>) -> Result<Vec<Snapshot>, ArrError> {
        let repo = self.db.arr();
        let items = repo.list().await?;
        let speeds: HashMap<RemoteId, f64> = self
            .downloads
            .get_active_downloads()
            .await
            .map(|list| list.into_iter().map(|d| (d.file_id, d.speed_bps)).collect())
            .unwrap_or_default();

        let times = repo.times().await?;
        let nas_paused = self.db.flags().get_bool(NAS_DOWNLOADS_PAUSED).await?;

        let mut out = Vec::new();
        for item in items
            .iter()
            .filter(|i| ids.is_none_or(|ids| matches(i, ids)))
        {
            let files = repo.files(&item.hash).await?;
            let mut paused = nas_paused;
            if !paused {
                // Held on Put.io, or every file still to download is paused (039)
                if let Some(id) = item.transfer_id.clone() {
                    paused = self.db.holds().is_held(id).await?;
                }
                if !paused && item.state == ArrState::Local {
                    let mut unfinished = 0;
                    let mut paused_files = 0;
                    for (id, _) in &files {
                        if let Some(row) = self.db.queue().get_by_file_id(id.clone()).await? {
                            unfinished += 1;
                            paused_files += i32::from(row.status == "paused");
                        }
                    }
                    paused = unfinished > 0 && unfinished == paused_files;
                }
            }
            let (completed_bytes, _) = repo.local_progress(&item.hash).await?;
            let speed: f64 = files.iter().filter_map(|(id, _)| speeds.get(id)).sum();
            let local = LocalProgress {
                completed_bytes,
                file_count: files.len() as i64,
                speed_bps: speed.max(0.0) as u64,
                paused,
            };
            let (added_on, changed_on) = times.get(&item.hash).copied().unwrap_or((0, 0));
            out.push(Snapshot {
                gated: self.gated(item).is_some(),
                item: item.clone(),
                local,
                added_on,
                changed_on,
            });
        }
        Ok(out)
    }

    /// Add a release the qBittorrent way (067): `save_path`, when given, names the folder
    /// and must be inside the download folder; otherwise `category` does, as in 011
    pub async fn add_in(
        &self,
        source: AddSource,
        category: &str,
        save_path: Option<&str>,
    ) -> Result<AddOutcome, ArrError> {
        match save_path.map(str::trim).filter(|p| !p.is_empty()) {
            Some(path) => self.add(source, Some(path)).await,
            None => {
                let category = normalize_arr_category(category)
                    .ok_or_else(|| ArrError::OutsideTarget(self.download_dir()))?;
                let dir = view::download_dir(&self.target, &category);
                self.add(source, Some(&dir)).await
            }
        }
    }

    /// Every category in use: those of the items and those read from the saved
    /// applications' putio-sync clients, sorted, without the empty one
    pub async fn categories(&self) -> Result<Vec<String>, ArrError> {
        let mut all: std::collections::BTreeSet<String> =
            self.db.arr().categories().await?.into_iter().collect();
        for info in self
            .clients
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
        {
            all.extend(info.categories.iter().cloned());
        }
        all.remove("");
        Ok(all.into_iter().collect())
    }

    /// The files of an item on disk, as paths below its category folder with their sizes;
    /// empty before anything is on disk. At most [`MAX_LISTED_FILES`], symlinks not followed.
    pub async fn files_on_disk(&self, item: &ArrItem) -> Vec<(String, u64)> {
        let Some(name) = item.output_name.clone() else {
            return Vec::new();
        };
        let Some(root) = output_path(&self.target, &item.category, &name) else {
            return Vec::new();
        };
        tokio::task::spawn_blocking(move || {
            let mut out = Vec::new();
            list_files(&root, &name, 0, &mut out);
            out.sort();
            out
        })
        .await
        .unwrap_or_default()
    }

    /// Hashes of the items `ids` name
    pub async fn resolve(&self, ids: &[ItemId]) -> Result<Vec<String>, ArrError> {
        let items = self.db.arr().list().await?;
        Ok(items
            .into_iter()
            .filter(|i| matches(i, ids))
            .map(|i| i.hash)
            .collect())
    }

    /// Remove an item (research R8). Put.io failures are logged; the rows go regardless.
    pub async fn remove(&self, hash: &str, delete_local: bool) -> Result<(), ArrError> {
        let repo = self.db.arr();
        let Some(item) = repo.get_by_hash(&hash.to_ascii_lowercase()).await? else {
            return Ok(());
        };
        info!(
            hash = %item.hash,
            name = %item.name,
            transfer_id = ?item.transfer_id,
            delete_local,
            "arr item removed"
        );
        if is_held(&item) {
            // Never on Put.io: end the hold under the lock its release takes (043 US3)
            let _guard = self.add_lock.lock().await;
            let (result, now) = (HoldResult::Removed, unix_now());
            if let Some(held) = self
                .db
                .held()
                .finish(&item.hash, result.as_str(), now)
                .await?
            {
                precheck_metrics::hold_ended(result, held_for(&held, now));
                self.update_held_gauge().await;
            }
        }

        if let Some(transfer_id) = &item.transfer_id {
            match self
                .client
                .cancel_transfers(vec![transfer_id.clone()])
                .await
            {
                Ok(()) => {}
                // Where a finished transfer is its files (Real-Debrid), there is nothing
                // to cancel: the files are deleted below, or kept
                Err(putio_sync_client::ClientError::Refused(_)) if item.file_id.is_some() => {
                    debug!(hash = %item.hash, "Transfer is finished; not cancelled")
                }
                Err(e) => {
                    warn!(hash = %item.hash, error = %error_chain(&e), "Failed to cancel Put.io transfer")
                }
            }
        }
        if let Some(file_id) = &item.file_id {
            if item.state == ArrState::Done || delete_local {
                if let Err(e) = self.client.delete_files(vec![file_id.clone()]).await {
                    warn!(hash = %item.hash, error = %error_chain(&e), "Failed to delete Put.io files");
                }
            }
        }

        let queue = self.db.queue();
        for (file_id, _) in repo.files(&item.hash).await? {
            match queue.get_by_file_id(file_id.clone()).await {
                Ok(Some(row)) if row.status == "completed" => {}
                Ok(Some(row)) => {
                    if row.status == "downloading" {
                        if let Err(e) = self.downloads.cancel_download(file_id.clone()).await {
                            warn!(file_id = file_id.log(), error = %e, "Failed to cancel download");
                        }
                    }
                    if let Err(e) = queue.remove(file_id.clone()).await {
                        warn!(file_id = file_id.log(), error = %e, "Failed to drop queued download");
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    warn!(file_id = file_id.log(), error = %e, "Failed to look up queued download")
                }
            }
        }

        if delete_local {
            if let Some(name) = &item.output_name {
                self.delete_output(&item, name).await;
            }
        }

        // A check still waiting for Put.io would hold the sync gate (042 data-model "States")
        if let Err(e) = self
            .db
            .releases()
            .resolve_pending_by_hash(&item.hash, Reason::Gone.key())
            .await
        {
            warn!(hash = %item.hash, error = %e, "Failed to resolve release checks");
        }
        repo.delete(&item.hash).await?;
        self.update_gauge().await;
        Ok(())
    }

    /// Delete `<target>/<category>/<name>`, only when it stays inside the target and is
    /// not the download folder, a category folder, the staging folder, or the same as
    /// or above another item's output
    async fn delete_output(&self, item: &ArrItem, name: &str) {
        let Some(path) = output_path(&self.target, &item.category, name) else {
            warn!(
                name,
                "Refusing to delete an arr item outside the target directory"
            );
            return;
        };
        let mut protected = Vec::new();
        let settings = self.settings();
        let mut categories: Vec<String> = settings
            .servers
            .iter()
            .filter_map(|s| s.category.clone())
            .collect();
        match self.db.arr().categories().await {
            Ok(used) => categories.extend(used),
            Err(e) => {
                warn!(error = %e, "Refusing to delete arr item data: categories unknown");
                return;
            }
        }
        match self.db.arr().list().await {
            Ok(items) => {
                for other in items.iter().filter(|o| o.hash != item.hash) {
                    if let Some(out) = &other.output_name {
                        protected.extend(output_path(&self.target, &other.category, out));
                    }
                }
            }
            Err(e) => {
                warn!(error = %e, "Refusing to delete arr item data: items unknown");
                return;
            }
        }
        for category in categories {
            if let Some(c) = normalize_arr_category(&category) {
                let mut dir = self.target.clone();
                dir.extend(c.split('/').filter(|s| !s.is_empty()));
                protected.push(dir.join(STAGING_DIR));
                protected.push(dir);
            }
        }
        if !delete_allowed(&self.target, &path, protected) {
            warn!(
                path = %path.display(),
                "Refusing to delete arr item data: the folder is shared with other data"
            );
            return;
        }
        let result = match tokio::fs::symlink_metadata(&path).await {
            Ok(meta) if meta.is_dir() => tokio::fs::remove_dir_all(&path).await,
            Ok(_) => tokio::fs::remove_file(&path).await,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        };
        match result {
            Ok(()) => info!(path = %path.display(), "Deleted arr item data"),
            Err(e) => warn!(path = %path.display(), error = %e, "Failed to delete arr item data"),
        }
    }

    async fn update_gauge(&self) {
        match self.db.arr().counts_by_state().await {
            Ok(counts) => {
                for (state, n) in counts {
                    metrics::set_items(item_state(state), n);
                }
            }
            Err(e) => debug!(error = %e, "Failed to count arr items"),
        }
    }
}

/// A magnet held before Put.io (043)
fn is_held(item: &ArrItem) -> bool {
    item.transfer_id.is_none()
        && item.state == ArrState::Putio
        && item.putio_status.as_deref() == Some(HELD)
}

/// How long a magnet was held
fn held_for(held: &Held, now: i64) -> Duration {
    Duration::from_secs((now - held.held_at).max(0) as u64)
}

/// How a hold ends with a Put.io transfer
enum HoldEnd {
    /// A later ask found a passing file list
    Found { cache: String, total: i64 },
    /// The hold ran out, or holding was turned off: checked on Put.io (042 US3)
    RanOut,
    /// The check is off for the category
    Unchecked,
}

/// An item a refresh follows on Put.io. Items rejected before Put.io have no transfer.
fn follows_putio(item: &ArrItem) -> bool {
    item.transfer_id.is_some() && (item.state == ArrState::Putio || recoverable(item))
}

/// A failed item whose transfer may come back (it failed on Put.io, not locally)
fn recoverable(item: &ArrItem) -> bool {
    item.state == ArrState::Failed && item.putio_status.as_deref() == Some("ERROR")
}

fn matches(item: &ArrItem, ids: &[ItemId]) -> bool {
    ids.iter().any(|id| match id {
        ItemId::Hash(h) => h.eq_ignore_ascii_case(&item.hash),
        ItemId::Id(n) => *n == item.id,
    })
}

fn item_state(state: ArrState) -> ArrItemState {
    match state {
        ArrState::Putio => ArrItemState::Putio,
        ArrState::Local => ArrItemState::Local,
        ArrState::Done => ArrItemState::Done,
        ArrState::Failed => ArrItemState::Failed,
    }
}

fn magnet_payload(magnet: String) -> Result<(String, Option<String>, Payload), ArrError> {
    let (hash, name) = infohash::from_magnet(&magnet).ok_or(ArrError::InvalidMagnet)?;
    Ok((hash, name, Payload::Magnet(magnet)))
}

fn torrent_payload(bytes: Vec<u8>) -> Result<(String, Option<String>, Payload), ArrError> {
    let (hash, name) = infohash::from_torrent(&bytes).ok_or(ArrError::InvalidTorrent)?;
    Ok((hash, name, Payload::Torrent(bytes)))
}

/// `<target>/<category>/<name>` when the name is a single safe component and the
/// category has no `..`
fn output_path(target: &Path, category: &str, name: &str) -> Option<PathBuf> {
    let safe_name = !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains('\0');
    let category = normalize_arr_category(category)?;
    if !safe_name {
        return None;
    }
    let mut path = target.to_path_buf();
    for segment in category.split('/').filter(|s| !s.is_empty()) {
        path.push(segment);
    }
    path.push(name);
    path.starts_with(target).then_some(path)
}

/// Name of the staging folder the downloader keeps beside finished files
const STAGING_DIR: &str = ".putio-sync-staging";

/// Whether `path` may be removed: not the download folder, not a staging folder, and
/// not equal to or above any path in `protected` (category folders, other items)
fn delete_allowed(target: &Path, path: &Path, mut protected: Vec<PathBuf>) -> bool {
    protected.push(target.to_path_buf());
    protected.push(target.join(STAGING_DIR));
    if path.file_name().is_some_and(|n| n == STAGING_DIR) {
        return false;
    }
    !protected.iter().any(|p| p.starts_with(path))
}

/// A category name as `[arr.categories.<name>]` and a release are compared
fn category_key(category: &str) -> String {
    category.trim().trim_matches('/').to_lowercase()
}

/// A transfer name worth showing: Put.io names a magnet it has no metadata for by the
/// link itself
fn real_name(name: &str) -> Option<&str> {
    let name = name.trim();
    (!name.is_empty() && !name.starts_with("magnet:")).then_some(name)
}

/// Whether an item has more than its hash (or a magnet link) for a name
fn has_real_name(item: &ArrItem) -> bool {
    item.name != item.hash && real_name(&item.name).is_some()
}

/// Feature 074: the daemon hands a stalled arr grab back through this, so the *arr
/// blocklists the release and searches for another
impl putio_sync_core::stall::StalledOwner for ArrService {
    fn owner<'a>(
        &'a self,
        id: &'a RemoteId,
    ) -> putio_sync_core::stall::BoxFuture<'a, Option<putio_sync_core::stall::Owner>> {
        Box::pin(async move {
            let item = match self.db.arr().get_by_transfer_id(id.clone()).await {
                Ok(item) => item?,
                Err(e) => {
                    warn!(transfer_id = %id, error = %e, "Failed to look up the arr item of a transfer");
                    return None;
                }
            };
            (item.state == ArrState::Putio).then_some(putio_sync_core::stall::Owner {
                category: item.category,
            })
        })
    }

    fn give_up<'a>(
        &'a self,
        id: &'a RemoteId,
        message: &'a str,
    ) -> putio_sync_core::stall::BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let item = self
                .db
                .arr()
                .get_by_transfer_id(id.clone())
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("no arr item has transfer {id}"))?;
            // Fail first, so the release is blocklisted even if the cancel fails
            self.fail(&item, message).await.map_err(|e| e.to_string())?;
            self.client
                .cancel_transfers(vec![id.clone()])
                .await
                .map_err(|e| {
                    format!(
                        "failed the item, but could not cancel the transfer: {}",
                        error_chain(&e)
                    )
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_names_match_without_case_spaces_or_slashes() {
        assert_eq!(category_key(" Sonarr/ "), "sonarr");
        assert_eq!(category_key("/tv-sonarr"), "tv-sonarr");
    }

    #[test]
    fn delete_refuses_shared_folders() {
        let target = Path::new("/downloads");
        let sonarr = PathBuf::from("/downloads/sonarr");
        // A torrent named like the category folder, in an empty category
        let path = output_path(target, "", "sonarr").unwrap();
        assert!(!delete_allowed(target, &path, vec![sonarr.clone()]));
        // The download folder and the staging folder
        assert!(!delete_allowed(target, target, vec![]));
        let staging = target.join(STAGING_DIR);
        assert!(!delete_allowed(target, &staging, vec![]));
        // Above another item's output
        let other = PathBuf::from("/downloads/sonarr/Show");
        assert!(!delete_allowed(target, &sonarr, vec![other.clone()]));
        // Same as another item's output
        assert!(!delete_allowed(target, &other, vec![other.clone()]));
        // A plain item folder is fine
        let own = output_path(target, "sonarr", "Show.S02").unwrap();
        assert!(delete_allowed(target, &own, vec![sonarr, other]));
    }

    #[test]
    fn output_paths_stay_inside() {
        let target = Path::new("/downloads");
        assert_eq!(
            output_path(target, "sonarr", "Show.S01"),
            Some(PathBuf::from("/downloads/sonarr/Show.S01"))
        );
        assert_eq!(
            output_path(target, "", "Movie"),
            Some(PathBuf::from("/downloads/Movie"))
        );
        assert_eq!(output_path(target, "sonarr", ".."), None);
        assert_eq!(output_path(target, "sonarr", "a/b"), None);
        assert_eq!(output_path(target, "../etc", "x"), None);
        assert_eq!(output_path(target, "sonarr", ""), None);
    }
}
