//! Real-Debrid as a provider (feature 069, T018). **Experimental**: written from the
//! public API documentation and checked only against a mock server, never against a
//! real account.
//!
//! How Real-Debrid differs from Put.io, and what this module does about it:
//!
//! - **No file tree.** The account holds torrents. A finished torrent with several
//!   chosen files is shown as a folder at the root, with the folders its file paths
//!   name inside it; a finished torrent with one chosen file is shown as that file at
//!   the root. An unfinished torrent has no files yet.
//! - **Ids are text.** A torrent is `rd:<torrent>`, a file `rd:<torrent>:<file number>`
//!   and a folder inside a torrent `rd:<torrent>:d<n>`.
//! - **A torrent waits until its files are chosen.** Every file is chosen
//!   (`selectFiles` with `all`) for a torrent this process added.
//! - **A download link takes two calls and runs out.** The torrent's `links` are matched
//!   to its chosen files by order, the file's link is exchanged with `unrestrict/link`,
//!   and the answer's size and name are checked against the file before anything is
//!   downloaded.
//! - **Only a whole torrent can be deleted.** See [`RealDebrid::delete_files`].
//! - **250 requests a minute.** Every call waits its turn in a limiter kept a little
//!   under that, and a 429 is tried again after a pause.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use reqwest::{Method, StatusCode};
use serde::Deserialize;
use tracing::{debug, warn};

use crate::error::{NOT_FOUND_MESSAGE, UNAUTHORIZED_MESSAGE};
use crate::models::magnet_hash;
use crate::{
    AccountInfo, Capabilities, ClientError, ClientResult, DiskInfo, Existing, FileEntry,
    FilesListResponse, Ledger, NewTransfer, Provider, Readded, RemoteId, Transfer, TransferSource,
};

/// The name in `[provider] name`
pub const NAME: &str = "real-debrid";
/// What people call it
pub const LABEL: &str = "Real-Debrid";
/// The provider name in an id: `rd:…`
pub const PREFIX: &str = "rd";
/// Where the API is
pub const DEFAULT_BASE_URL: &str = "https://api.real-debrid.com/rest/1.0";
/// An environment variable that points the provider at another address, so the program
/// can be tried against a mock. Read by debug builds only: a release build always
/// sends the token to [`DEFAULT_BASE_URL`].
pub const BASE_URL_VAR: &str = "PUTIO_SYNC_REAL_DEBRID_URL";

/// What Real-Debrid can do beyond the core operations: none of the optional features.
/// Its links run out, and a download link is fetched without the account's token.
pub const CAPABILITIES: Capabilities = Capabilities {
    folders: false,
    move_rename: false,
    save_into_folder: false,
    subtitle_lookup: false,
    mp4_conversion: false,
    search: true,
    retry_transfer: true,
    readd: true,
    clean_transfers: false,
    transfer_callback: false,
    upload: false,
    torrent_file: true,
    authenticated_downloads: false,
    lasting_links: false,
};

/// Requests allowed in [`RATE_WINDOW`]. Real-Debrid allows 250; a refused request
/// counts too, so this stays under it.
const RATE_LIMIT: usize = 240;
const RATE_WINDOW: Duration = Duration::from_secs(60);
/// Torrents asked for per page of the list
const PAGE_SIZE: usize = 100;
/// How many times a rate-limited or unavailable call is sent again
const BUSY_RETRIES: u32 = 3;
/// The first pause before sending a refused call again; it doubles each time
const BUSY_DELAY: Duration = Duration::from_secs(5);
/// How long a new magnet is given to become a torrent whose files can be chosen
const CONVERSION_CHECKS: u32 = 5;

/// A sliding window: at most `max` requests in any `window`
struct Limiter {
    max: usize,
    window: Duration,
    sent: tokio::sync::Mutex<VecDeque<Instant>>,
}

impl Limiter {
    fn new(max: usize, window: Duration) -> Self {
        Self {
            max: max.max(1),
            window,
            sent: tokio::sync::Mutex::new(VecDeque::new()),
        }
    }

    /// Wait until a request may be sent, and count it
    async fn acquire(&self) {
        loop {
            let wait = {
                let mut sent = self.sent.lock().await;
                let now = Instant::now();
                while sent
                    .front()
                    .is_some_and(|at| now.duration_since(*at) >= self.window)
                {
                    sent.pop_front();
                }
                if sent.len() < self.max {
                    sent.push_back(now);
                    return;
                }
                let oldest = *sent.front().expect("the window is full");
                self.window.saturating_sub(now.duration_since(oldest))
            };
            tokio::time::sleep(wait.max(Duration::from_millis(1))).await;
        }
    }
}

/// `1`, `true` or `"1"`: Real-Debrid writes a file's `selected` as a number
fn truthy<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Bool(b) => b,
        serde_json::Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
        serde_json::Value::String(s) => s == "1" || s == "true",
        _ => false,
    })
}

/// One file of a torrent
#[derive(Debug, Clone, Deserialize)]
struct TorrentFile {
    id: i64,
    /// Starts with `/`, relative to the torrent
    #[serde(default)]
    path: String,
    #[serde(default)]
    bytes: i64,
    #[serde(default, deserialize_with = "truthy")]
    selected: bool,
}

/// A torrent, from the list (no `files`) or from its own page
#[derive(Debug, Clone, Deserialize)]
struct Torrent {
    id: String,
    #[serde(default)]
    filename: String,
    /// The info hash, in hex
    #[serde(default)]
    hash: String,
    #[serde(default)]
    bytes: i64,
    #[serde(default)]
    progress: f64,
    #[serde(default)]
    status: String,
    #[serde(default)]
    added: String,
    #[serde(default)]
    ended: Option<String>,
    #[serde(default)]
    speed: Option<i64>,
    #[serde(default)]
    seeders: Option<i64>,
    #[serde(default)]
    links: Vec<String>,
    #[serde(default)]
    files: Vec<TorrentFile>,
}

impl Torrent {
    /// A torrent Real-Debrid took that could not be looked at yet
    fn added(id: &str) -> Self {
        Self {
            id: id.to_string(),
            filename: String::new(),
            hash: String::new(),
            bytes: 0,
            progress: 0.0,
            status: "magnet_conversion".to_string(),
            added: String::new(),
            ended: None,
            speed: None,
            seeders: None,
            links: Vec::new(),
            files: Vec::new(),
        }
    }

    fn finished(&self) -> bool {
        self.status == "downloaded"
    }

    /// The chosen files, in the order Real-Debrid lists them
    fn chosen(&self) -> Vec<&TorrentFile> {
        self.files.iter().filter(|f| f.selected).collect()
    }

    /// Every folder the chosen files' paths name, sorted; a folder's place in this
    /// list is the number in its id
    fn dirs(&self) -> Vec<String> {
        let mut dirs = BTreeSet::new();
        for file in self.chosen() {
            let (mut dir, _) = split_path(&file.path);
            while !dir.is_empty() {
                dirs.insert(dir.to_string());
                dir = dir.rsplit_once('/').map(|(up, _)| up).unwrap_or("");
            }
        }
        dirs.into_iter().collect()
    }
}

/// `/Season 1/a.mkv` as (`Season 1`, `a.mkv`); a file at the top has an empty folder
fn split_path(path: &str) -> (&str, &str) {
    let path = path.trim_matches('/');
    path.rsplit_once('/').unwrap_or(("", path))
}

#[derive(Debug, Deserialize)]
struct Added {
    id: String,
}

#[derive(Debug, Deserialize)]
struct User {
    #[serde(default)]
    id: i64,
    #[serde(default)]
    username: String,
    #[serde(default)]
    email: String,
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    avatar: Option<String>,
    /// Seconds of premium left
    #[serde(default)]
    premium: i64,
}

/// `GET /torrents/activeCount`
#[derive(Debug, Deserialize)]
struct ActiveCount {
    #[serde(default)]
    nb: u32,
    #[serde(default)]
    limit: u32,
}

#[derive(Debug, Deserialize)]
struct Unrestricted {
    #[serde(default)]
    filename: String,
    #[serde(default)]
    filesize: i64,
    #[serde(default)]
    download: String,
}

#[derive(Debug, Default, Deserialize)]
struct ErrorBody {
    #[serde(default)]
    error: String,
    #[serde(default)]
    error_code: Option<i64>,
}

/// What an id of this provider names
#[derive(Debug, PartialEq, Eq)]
enum Own<'a> {
    Torrent(&'a str),
    File(&'a str, i64),
    Dir(&'a str, usize),
}

fn own(id: &RemoteId) -> ClientResult<Own<'_>> {
    let not_ours = || ClientError::InternalError(format!("{id} is not a Real-Debrid id"));
    let (prefix, rest) = id.provider_id().ok_or_else(not_ours)?;
    if prefix != PREFIX || rest.is_empty() {
        return Err(not_ours());
    }
    let Some((torrent, part)) = rest.split_once(':') else {
        return Ok(Own::Torrent(rest));
    };
    if torrent.is_empty() {
        return Err(not_ours());
    }
    if let Some(n) = part.strip_prefix('d') {
        return n
            .parse()
            .map(|n| Own::Dir(torrent, n))
            .map_err(|_| not_ours());
    }
    part.parse()
        .map(|n| Own::File(torrent, n))
        .map_err(|_| not_ours())
}

/// An id of ours. Real-Debrid never answers with an empty torrent id; if it did, the id
/// would be `rd:` alone rather than 0, which is Put.io's top folder.
fn text_id(rest: &str) -> RemoteId {
    RemoteId::text(PREFIX, rest)
        .or_else(|_| RemoteId::text(PREFIX, "?"))
        .expect("a fixed id is valid")
}

fn torrent_id(torrent: &str) -> RemoteId {
    text_id(torrent)
}

fn file_id(torrent: &str, file: i64) -> RemoteId {
    text_id(&format!("{torrent}:{file}"))
}

fn dir_id(torrent: &str, n: usize) -> RemoteId {
    text_id(&format!("{torrent}:d{n}"))
}

fn not_found() -> ClientError {
    ClientError::ApiError(NOT_FOUND_MESSAGE.to_string())
}

/// `VIDEO`, `AUDIO` or `FILE`, from the name
fn file_type(name: &str) -> &'static str {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "mkv" | "mp4" | "avi" | "mov" | "m4v" | "wmv" | "ts" | "m2ts" | "webm" | "mpg" | "mpeg"
        | "flv" => "VIDEO",
        "mp3" | "flac" | "m4a" | "ogg" | "opus" | "wav" | "aac" => "AUDIO",
        _ => "FILE",
    }
}

fn entry(id: RemoteId, name: &str, size: i64, parent: RemoteId, folder: bool) -> FileEntry {
    FileEntry {
        id,
        name: name.to_string(),
        size,
        file_type: if folder { "FOLDER" } else { file_type(name) }.to_string(),
        parent_id: Some(parent),
        content_type: None,
        created_at: None,
        first_accessed_at: None,
        is_folder: folder,
        is_shared: false,
        screenshot: None,
        opensubtitles_hash: None,
        crc32: None,
        extension: (!folder)
            .then(|| name.rsplit_once('.').map(|(_, e)| e.to_string()))
            .flatten(),
        sort_by: None,
    }
}

/// The app's transfer state for a Real-Debrid status, and what to say for a failed one
fn status_of(status: &str) -> (&'static str, Option<&'static str>) {
    match status {
        "magnet_conversion" => ("PREPARING_DOWNLOAD", None),
        "waiting_files_selection" => ("WAITING", None),
        "queued" => ("IN_QUEUE", None),
        "downloading" => ("DOWNLOADING", None),
        "compressing" | "uploading" => ("COMPLETING", None),
        "downloaded" => ("COMPLETED", None),
        "magnet_error" => ("ERROR", Some("Real-Debrid could not read the magnet link")),
        "virus" => ("ERROR", Some("Real-Debrid found a virus in the torrent")),
        "dead" => ("ERROR", Some("The torrent is dead: nobody has its files")),
        "error" => ("ERROR", Some("Real-Debrid could not download the torrent")),
        // A status added later: not finished, not failed
        _ => ("IN_QUEUE", None),
    }
}

/// The error for an answer that is not a success
fn error_for(status: StatusCode, body: &str) -> ClientError {
    let parsed: ErrorBody = serde_json::from_str(body).unwrap_or_default();
    let text = if parsed.error.is_empty() {
        status.canonical_reason().unwrap_or("error").to_string()
    } else {
        parsed.error.clone()
    };
    let code = parsed.error_code;
    let said = match code {
        Some(code) => format!("Real-Debrid error {code} ({text})"),
        None => format!("Real-Debrid: {text}"),
    };
    match code {
        // Bad token
        Some(8) => return ClientError::ApiError(UNAUTHORIZED_MESSAGE.to_string()),
        Some(7) => return not_found(),
        // What waiting does not change: permission denied, account locked or not
        // activated, hoster not supported or not for free users, this IP address not
        // allowed, file unavailable or not allowed, torrent too big or not valid,
        // infringing file
        Some(9 | 14 | 15 | 16 | 20 | 22 | 24 | 28 | 29 | 30 | 35) => {
            return ClientError::Refused(said)
        }
        // Slow down, too many requests
        Some(5 | 34) => {
            return ClientError::ApiError(format!("API error (429 Too Many Requests): {said}"))
        }
        // Too many active downloads, traffic used up, fair usage limit, hoster or
        // service unavailable for now: later may work
        Some(17 | 18 | 19 | 21 | 23 | 25 | 36) => {
            return ClientError::ApiError(format!("API error (503 Service Unavailable): {said}"))
        }
        _ => {}
    }
    match status {
        StatusCode::UNAUTHORIZED => ClientError::ApiError(UNAUTHORIZED_MESSAGE.to_string()),
        StatusCode::NOT_FOUND => not_found(),
        // `is_transient` reads the status from this text: a 4xx other than 408 and 429
        // is not tried again, a 5xx is
        _ => ClientError::ApiError(format!("API error ({status}): {said}")),
    }
}

/// Real-Debrid's error for adding a torrent the account already has
const ALREADY_ACTIVE: i64 = 33;

/// Whether `error` is Real-Debrid saying the torrent is already on the account
fn already_active(error: &ClientError) -> bool {
    error
        .to_string()
        .contains(&format!("Real-Debrid error {ALREADY_ACTIVE} "))
}

/// Whether an answer says "not now": the rate limit, or the service being down
fn busy(status: StatusCode, body: &str) -> bool {
    let code = serde_json::from_str::<ErrorBody>(body)
        .ok()
        .and_then(|b| b.error_code);
    match code {
        Some(5 | 34) => true,
        Some(_) => false,
        None => {
            status == StatusCode::TOO_MANY_REQUESTS || status == StatusCode::SERVICE_UNAVAILABLE
        }
    }
}

pub mod device;

/// How long before an access token runs out it is renewed
const RENEW_BEFORE: i64 = 10 * 60;

/// After a renewal fails, how long before it is tried again
const RENEW_BACKOFF: Duration = Duration::from_secs(30);

/// A device sign-in in use: what renews the token, and who is told
struct Renewal {
    signin: device::Signin,
    saved: Option<device::SigninSaved>,
    /// When a renewal last failed
    failed_at: Option<std::time::Instant>,
}

/// The API's address: [`DEFAULT_BASE_URL`] unless a debug build has [`BASE_URL_VAR`] set
pub(crate) fn default_base() -> String {
    std::env::var(BASE_URL_VAR)
        .ok()
        .filter(|v| cfg!(debug_assertions) && !v.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_URL.to_string())
}

/// A Real-Debrid account
pub struct RealDebrid {
    /// Swapped by [`Provider::set_token`] when the config's token changes
    token: std::sync::RwLock<String>,
    base: String,
    api: reqwest::Client,
    downloads: reqwest::Client,
    limiter: Limiter,
    page_size: usize,
    busy_delay: Duration,
    /// Finished torrents' pages: a finished torrent does not change
    infos: Mutex<HashMap<String, Arc<Torrent>>>,
    /// Torrents this process added that still wait for their files to be chosen
    to_select: Mutex<HashSet<String>>,
    /// Files asked to be deleted, per torrent, until every chosen file of it is
    marked: Mutex<HashMap<String, HashSet<i64>>>,
    /// Torrents putio-sync added, kept in the ledger when there is one (071, FR-018)
    ours: Mutex<HashSet<String>>,
    /// Torrents of `ours` the ledger has not saved yet: tried again on the next read
    unsaved: Mutex<HashSet<String>>,
    /// What to do with the torrents putio-sync did not add
    existing: Existing,
    /// Where `ours` and `marked` outlive a restart; set once the database is open
    ledger: std::sync::RwLock<Option<Arc<dyn Ledger>>>,
    /// Whether the ledger's contents have been read in
    loaded: tokio::sync::Mutex<bool>,
    /// Set for a device sign-in, whose token runs out and is renewed
    renewal: tokio::sync::Mutex<Option<Renewal>>,
    /// Tokens the device sign-in held: the config handing one back is not a new token
    issued: Mutex<Vec<String>>,
    /// A token was pasted over the device sign-in: the renewal is dropped
    pasted: std::sync::atomic::AtomicBool,
}

impl std::fmt::Debug for RealDebrid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the token
        f.debug_struct("RealDebrid")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl RealDebrid {
    /// The account `token` (a private API token) signs in to. The address is
    /// [`DEFAULT_BASE_URL`] unless a debug build has [`BASE_URL_VAR`] set.
    pub fn new(token: String) -> Self {
        Self::with_base_url(token, default_base())
    }

    /// The same, with the API at `base` (a test's mock server)
    pub fn with_base_url(token: String, base: impl Into<String>) -> Self {
        Self {
            token: std::sync::RwLock::new(token.trim().to_string()),
            base: base.into().trim_end_matches('/').to_string(),
            api: reqwest::Client::builder()
                .timeout(Duration::from_secs(30))
                .build()
                .expect("Failed to create HTTP client"),
            downloads: crate::client::download_http_client(),
            limiter: Limiter::new(RATE_LIMIT, RATE_WINDOW),
            page_size: PAGE_SIZE,
            busy_delay: BUSY_DELAY,
            infos: Mutex::default(),
            to_select: Mutex::default(),
            marked: Mutex::default(),
            ours: Mutex::default(),
            unsaved: Mutex::default(),
            existing: Existing::Download,
            ledger: std::sync::RwLock::new(None),
            loaded: tokio::sync::Mutex::new(false),
            renewal: tokio::sync::Mutex::new(None),
            issued: Mutex::default(),
            pasted: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Signed in with the device sign-in `signin`: its token is renewed a little before
    /// it runs out, and when Real-Debrid refuses it. `saved` is called with each
    /// renewed sign-in.
    pub fn with_signin(
        mut self,
        signin: device::Signin,
        saved: Option<device::SigninSaved>,
    ) -> Self {
        self.token = std::sync::RwLock::new(signin.token.trim().to_string());
        self.issued = Mutex::new(vec![signin.token.trim().to_string()]);
        self.renewal = tokio::sync::Mutex::new(Some(Renewal {
            signin,
            saved,
            failed_at: None,
        }));
        self
    }

    /// `token` was held by the device sign-in. The last few are kept.
    fn note_issued(&self, token: &str) {
        let mut issued = locked(&self.issued);
        issued.push(token.trim().to_string());
        let extra = issued.len().saturating_sub(4);
        issued.drain(..extra);
    }

    fn current_token(&self) -> String {
        self.token.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Renew a device sign-in's token when it is about to run out, or, with `refused`
    /// (the token Real-Debrid just refused), now. `true` when the token in use is
    /// another one than before. A pasted API token has nothing to renew.
    async fn renew(&self, refused: Option<&str>) -> bool {
        let mut held = self.renewal.lock().await;
        if self.pasted.swap(false, std::sync::atomic::Ordering::SeqCst) && held.is_some() {
            debug!("A token was pasted over the Real-Debrid code sign-in; it is no longer renewed");
            *held = None;
            locked(&self.issued).clear();
        }
        let Some(renewal) = held.as_mut() else {
            return false;
        };
        if renewal
            .failed_at
            .is_some_and(|at| at.elapsed() < RENEW_BACKOFF)
        {
            return false;
        }
        match refused {
            // Another call renewed it while this one waited
            Some(refused) if refused != self.current_token() => return true,
            Some(_) => {}
            None => {
                let at = renewal.signin.expires_at;
                if at == 0 || at - device::now() > RENEW_BEFORE {
                    return false;
                }
            }
        }
        match device::renew(Some(&self.base), &renewal.signin).await {
            Ok(new) => {
                self.note_issued(&new.token);
                *self.token.write().unwrap_or_else(|e| e.into_inner()) = new.token.clone();
                renewal.signin = new;
                renewal.failed_at = None;
                debug!("Real-Debrid token renewed");
                if let Some(saved) = &renewal.saved {
                    saved(&renewal.signin);
                }
                true
            }
            Err(e) => {
                warn!(
                    "Real-Debrid token not renewed: {e}; trying again in {}s",
                    RENEW_BACKOFF.as_secs()
                );
                renewal.failed_at = Some(std::time::Instant::now());
                false
            }
        }
    }

    /// What to do with the torrents putio-sync did not add. With [`Existing::Ignore`]
    /// and no ledger, only the torrents this process added are listed: the others are
    /// never taken as ours, even though ours from before a restart are not known.
    pub fn with_existing(mut self, existing: Existing) -> Self {
        self.existing = existing;
        self
    }

    fn ledger(&self) -> Option<Arc<dyn Ledger>> {
        self.ledger
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Only putio-sync's own torrents are listed. Without a ledger that is the ones
    /// this process added: ignore never falls back to listing every torrent.
    fn only_ours(&self) -> bool {
        self.existing == Existing::Ignore
    }

    /// Read the ledger in, once, and save what an earlier write could not. A read that
    /// fails is tried again next time, and is the error.
    async fn load(&self) -> ClientResult<()> {
        let Some(ledger) = self.ledger() else {
            return Ok(());
        };
        let mut loaded = self.loaded.lock().await;
        if !*loaded {
            let kept = ledger.load(NAME).await.map_err(|e| {
                warn!(error = %e, "Could not read which Real-Debrid torrents are putio-sync's");
                ClientError::InternalError(format!(
                    "Could not read which Real-Debrid torrents putio-sync added: {e}"
                ))
            })?;
            locked(&self.ours).extend(kept.ours);
            let mut marked = locked(&self.marked);
            for (torrent, files) in kept.marks {
                marked.entry(torrent).or_default().extend(files);
            }
            *loaded = true;
        }
        drop(loaded);
        let unsaved: Vec<String> = locked(&self.unsaved).iter().cloned().collect();
        for torrent in unsaved {
            if ledger.added(NAME, &torrent).await.is_ok() {
                locked(&self.unsaved).remove(&torrent);
            }
        }
        Ok(())
    }

    /// `torrent` is putio-sync's: listed, and its files chosen, after a restart too. A
    /// write the ledger refuses is tried again on the next read of the torrents.
    async fn remember(&self, torrent: &str) {
        if !locked(&self.ours).insert(torrent.to_string()) {
            return;
        }
        if let Some(ledger) = self.ledger() {
            if let Err(e) = ledger.added(NAME, torrent).await {
                warn!(torrent, error = %e, "Could not save that putio-sync added the torrent; trying again later");
                locked(&self.unsaved).insert(torrent.to_string());
            }
        }
    }

    /// At most `max` requests in any `window` (tests)
    pub fn with_rate_limit(mut self, max: usize, window: Duration) -> Self {
        self.limiter = Limiter::new(max, window);
        self
    }

    /// Torrents per page of the list (tests)
    pub fn with_page_size(mut self, page_size: usize) -> Self {
        self.page_size = page_size.max(1);
        self
    }

    /// The first pause before a refused call is sent again (tests)
    pub fn with_busy_delay(mut self, delay: Duration) -> Self {
        self.busy_delay = delay;
        self
    }

    /// Send one call, waiting for the limiter each time, again after a pause when the
    /// answer is "not now". Returns the status, `X-Total-Count` and the body of a
    /// success; anything else is an error.
    async fn send(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        form: Option<&[(&str, &str)]>,
        body: Option<&[u8]>,
    ) -> ClientResult<(StatusCode, Option<usize>, String)> {
        let url = format!("{}{}", self.base, path);
        let mut attempt = 0;
        let mut renewed = false;
        loop {
            self.renew(None).await;
            self.limiter.acquire().await;
            let token = self.current_token();
            let mut request = self
                .api
                .request(method.clone(), &url)
                .bearer_auth(&token)
                .query(query);
            if let Some(form) = form {
                request = request.form(form);
            }
            if let Some(body) = body {
                request = request.body(body.to_vec());
            }
            let response = request.send().await?;
            let status = response.status();
            let total = response
                .headers()
                .get("X-Total-Count")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse().ok());
            let text = response.text().await?;
            if status.is_success() {
                return Ok((status, total, text));
            }
            // A refused token of a device sign-in is renewed once, and the call sent again
            if status == StatusCode::UNAUTHORIZED && !renewed {
                renewed = true;
                if self.renew(Some(&token)).await {
                    continue;
                }
            }
            if busy(status, &text) && attempt < BUSY_RETRIES {
                let delay = self.busy_delay * 2u32.pow(attempt);
                attempt += 1;
                debug!(
                    path,
                    status = status.as_u16(),
                    attempt,
                    "Real-Debrid said not now; waiting {:.1}s",
                    delay.as_secs_f64()
                );
                tokio::time::sleep(delay).await;
                continue;
            }
            return Err(error_for(status, &text));
        }
    }

    async fn get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> ClientResult<T> {
        let (_, _, text) = self.send(Method::GET, path, query, None, None).await?;
        parse(&text)
    }

    /// The account, which is also the check that a token works
    async fn user(&self) -> ClientResult<User> {
        self.get("/user", &[]).await
    }

    /// The torrents to show: every one, or with [`Existing::Ignore`] only those
    /// putio-sync added. With ignore, a ledger that cannot be read is an error, not an
    /// empty list.
    async fn torrents(&self) -> ClientResult<Vec<Torrent>> {
        let mut all = self.all_torrents().await?;
        if self.only_ours() {
            let ours = locked(&self.ours);
            all.retain(|t| ours.contains(&t.id));
        }
        Ok(all)
    }

    /// Every torrent of the account, page by page
    async fn all_torrents(&self) -> ClientResult<Vec<Torrent>> {
        if let Err(e) = self.load().await {
            if self.only_ours() {
                return Err(e);
            }
        }
        let mut all: Vec<Torrent> = Vec::new();
        let mut page = 1usize;
        loop {
            let query = [
                ("page", page.to_string()),
                ("limit", self.page_size.to_string()),
            ];
            let (status, total, text) = self
                .send(Method::GET, "/torrents", &query, None, None)
                .await?;
            // An account with no torrents answers 204 with no body
            let batch: Vec<Torrent> = if status == StatusCode::NO_CONTENT || text.trim().is_empty()
            {
                Vec::new()
            } else {
                parse(&text)?
            };
            let got = batch.len();
            all.extend(batch);
            let done = match total {
                Some(total) => all.len() >= total,
                None => got < self.page_size,
            };
            if done || got == 0 {
                break;
            }
            page += 1;
        }
        self.choose_waiting(&mut all).await;
        Ok(all)
    }

    /// Choose every file of each torrent putio-sync added that now waits for it: added
    /// by this process, or, with a ledger, before a restart
    async fn choose_waiting(&self, torrents: &mut [Torrent]) {
        let waiting: Vec<String> = {
            let mut to_select = locked(&self.to_select);
            to_select.retain(|id| torrents.iter().any(|t| &t.id == id));
            let ours = locked(&self.ours);
            torrents
                .iter()
                .filter(|t| {
                    t.status == "waiting_files_selection"
                        && (to_select.contains(&t.id) || ours.contains(&t.id))
                })
                .map(|t| t.id.clone())
                .collect()
        };
        for id in waiting {
            match self.select_all(&id).await {
                Ok(()) => {
                    if let Some(t) = torrents.iter_mut().find(|t| t.id == id) {
                        t.status = "queued".to_string();
                    }
                }
                Err(e) => warn!(torrent = %id, error = %e, "Could not choose the torrent's files"),
            }
        }
    }

    /// The transfer of the torrent with info hash `hash` that the account holds, if the
    /// list can be read and has it. Asked to add it, putio-sync takes it as its own.
    async fn held(&self, hash: Option<String>) -> Option<Transfer> {
        let hash = hash?;
        let torrents = self.all_torrents().await.ok()?;
        let torrent = torrents
            .iter()
            .find(|t| t.hash.eq_ignore_ascii_case(&hash))?;
        self.remember(&torrent.id).await;
        let info = match torrent.finished() {
            true => Some(self.info(&torrent.id).await.ok()?),
            false => None,
        };
        self.as_transfer(torrent, info.as_deref()).ok()
    }

    /// After an add: wait for a magnet to become a torrent, then choose every file
    async fn start_added(&self, id: &str) -> ClientResult<Transfer> {
        let mut info = self.info(id).await?;
        for _ in 0..CONVERSION_CHECKS {
            if info.status != "magnet_conversion" {
                break;
            }
            tokio::time::sleep(self.busy_delay.min(Duration::from_secs(1))).await;
            info = self.info(id).await?;
        }
        let mut torrent = (*info).clone();
        if torrent.status == "waiting_files_selection" {
            self.select_all(id).await?;
            torrent.status = "queued".to_string();
        }
        // Still converting: the next look at the transfer list chooses the files
        self.as_transfer(&torrent, Some(&torrent))
    }

    /// `selectFiles` with `all`: the torrent starts
    async fn select_all(&self, torrent: &str) -> ClientResult<()> {
        self.send(
            Method::POST,
            &format!("/torrents/selectFiles/{torrent}"),
            &[],
            Some(&[("files", "all")]),
            None,
        )
        .await?;
        locked(&self.to_select).remove(torrent);
        Ok(())
    }

    /// A torrent's own page. A finished torrent's is kept, since it no longer changes.
    async fn info(&self, torrent: &str) -> ClientResult<Arc<Torrent>> {
        if let Some(known) = locked(&self.infos).get(torrent) {
            return Ok(known.clone());
        }
        let info: Torrent = self.get(&format!("/torrents/info/{torrent}"), &[]).await?;
        let info = Arc::new(info);
        if info.finished() {
            locked(&self.infos).insert(torrent.to_string(), info.clone());
        }
        Ok(info)
    }

    async fn forget(&self, torrent: &str) {
        locked(&self.infos).remove(torrent);
        locked(&self.marked).remove(torrent);
        locked(&self.to_select).remove(torrent);
        locked(&self.unsaved).remove(torrent);
        let was_kept = locked(&self.ours).remove(torrent);
        if let Some(ledger) = self.ledger() {
            if let Err(e) = ledger.forget(NAME, torrent).await {
                warn!(torrent, was_kept, error = %e, "Could not drop a deleted torrent from the database");
            }
        }
    }

    /// The transfer a torrent is. A finished one names what it left: its one file, or
    /// its folder.
    fn as_transfer(&self, torrent: &Torrent, info: Option<&Torrent>) -> ClientResult<Transfer> {
        let (status, failure) = status_of(&torrent.status);
        let made = info
            .filter(|i| i.finished())
            .map(|info| match info.chosen().as_slice() {
                [only] => file_id(&torrent.id, only.id),
                _ => torrent_id(&torrent.id),
            });
        let value = serde_json::json!({
            "id": torrent_id(&torrent.id),
            "name": torrent.filename,
            "size": torrent.bytes,
            "status": status,
            "down_speed": torrent.speed,
            "percent_done": torrent.progress.round() as i32,
            "peers_connected": torrent.seeders,
            "estimated_time": null,
            "seconds_seeding": null,
            "error_message": failure,
            "created_at": torrent.added,
            "finished_at": torrent.ended,
            "save_parent_id": 0,
            "file_id": made,
            "type": "TORRENT",
            "status_message": (torrent.status == "waiting_files_selection")
                .then_some("Waiting for its files to be chosen on Real-Debrid"),
        });
        serde_json::from_value(value).map_err(|e| ClientError::SerializationError(e.to_string()))
    }

    /// What a finished torrent shows at the root: its one file, or itself as a folder
    fn root_entry(info: &Torrent) -> FileEntry {
        let chosen = info.chosen();
        let mut entry = match chosen.as_slice() {
            [only] => entry(
                file_id(&info.id, only.id),
                split_path(&only.path).1,
                only.bytes,
                0.into(),
                false,
            ),
            _ => entry(
                torrent_id(&info.id),
                &info.filename,
                chosen.iter().map(|f| f.bytes).sum(),
                0.into(),
                true,
            ),
        };
        entry.created_at = (!info.added.is_empty()).then(|| info.added.clone());
        entry
    }

    /// The folders and files directly inside `dir` of a torrent (`""` is its top)
    fn children(info: &Torrent, dir: &str) -> Vec<FileEntry> {
        let dirs = info.dirs();
        let parent = match dirs.iter().position(|d| d == dir) {
            Some(n) => dir_id(&info.id, n),
            None => torrent_id(&info.id),
        };
        let mut out = Vec::new();
        for (n, sub) in dirs.iter().enumerate() {
            let (up, name) = sub.rsplit_once('/').unwrap_or(("", sub));
            if up == dir {
                let size = info
                    .chosen()
                    .iter()
                    .filter(|f| {
                        let (d, _) = split_path(&f.path);
                        d == sub || d.starts_with(&format!("{sub}/"))
                    })
                    .map(|f| f.bytes)
                    .sum();
                out.push(entry(dir_id(&info.id, n), name, size, parent.clone(), true));
            }
        }
        for file in info.chosen() {
            let (d, name) = split_path(&file.path);
            if d == dir {
                out.push(entry(
                    file_id(&info.id, file.id),
                    name,
                    file.bytes,
                    parent.clone(),
                    false,
                ));
            }
        }
        out
    }

    /// The entry `id` names inside a finished torrent
    fn entry_in(info: &Torrent, id: &Own<'_>) -> ClientResult<FileEntry> {
        match id {
            Own::Torrent(_) => {
                let mut folder = Self::root_entry(info);
                if !folder.is_folder {
                    // A one-file torrent asked for by its own id: still a folder here
                    folder = entry(
                        torrent_id(&info.id),
                        &info.filename,
                        folder.size,
                        0.into(),
                        true,
                    );
                }
                Ok(folder)
            }
            Own::File(_, n) => {
                let chosen = info.chosen();
                let file = chosen.iter().find(|f| f.id == *n).ok_or_else(not_found)?;
                if chosen.len() == 1 {
                    return Ok(Self::root_entry(info));
                }
                let (dir, _) = split_path(&file.path);
                Self::children(info, dir)
                    .into_iter()
                    .find(|e| e.id == file_id(&info.id, *n))
                    .ok_or_else(not_found)
            }
            Own::Dir(_, n) => {
                let dirs = info.dirs();
                let dir = dirs.get(*n).ok_or_else(not_found)?;
                let up = dir.rsplit_once('/').map(|(up, _)| up).unwrap_or("");
                Self::children(info, up)
                    .into_iter()
                    .find(|e| e.id == dir_id(&info.id, *n))
                    .ok_or_else(not_found)
            }
        }
    }

    /// The link to download the file `n` of `torrent` from: the file's place among the
    /// chosen files picks one of the torrent's links, `unrestrict/link` turns it into
    /// an address, and the answer has to be that file.
    async fn link(&self, torrent: &str, n: i64) -> ClientResult<String> {
        let info = self.info(torrent).await?;
        if !info.finished() {
            return Err(ClientError::ApiError(format!(
                "API error (503 Service Unavailable): Real-Debrid has not finished the torrent ({})",
                info.status
            )));
        }
        let chosen = info.chosen();
        let place = chosen
            .iter()
            .position(|f| f.id == n)
            .ok_or_else(not_found)?;
        let file = chosen[place];
        if info.links.len() != chosen.len() {
            return Err(ClientError::Refused(format!(
                "Real-Debrid gives {} link(s) for the {} chosen file(s) of \"{}\", so the link for \
                 one file cannot be told from another's; nothing was downloaded",
                info.links.len(),
                chosen.len(),
                info.filename
            )));
        }
        let (_, _, text) = self
            .send(
                Method::POST,
                "/unrestrict/link",
                &[],
                Some(&[("link", info.links[place].as_str())]),
                None,
            )
            .await?;
        let got: Unrestricted = parse(&text)?;
        let (_, name) = split_path(&file.path);
        let same_size = got.filesize == file.bytes;
        let same_name = got.filename == name;
        // The size has to match. The name too, unless no other chosen file has this
        // size: Real-Debrid may write a name differently, but then the size alone says
        // which file it is.
        let only_of_size = chosen.iter().filter(|f| f.bytes == file.bytes).count() == 1;
        if !same_size || !(same_name || only_of_size) {
            return Err(ClientError::Refused(format!(
                "Real-Debrid's link for \"{name}\" ({} bytes) is for \"{}\" ({} bytes); not \
                 downloaded, so the wrong file is not saved under this name",
                file.bytes, got.filename, got.filesize
            )));
        }
        if got.download.is_empty() {
            return Err(ClientError::SerializationError(
                "Real-Debrid's answer has no download link".to_string(),
            ));
        }
        Ok(got.download)
    }

    /// Delete `torrent` and add it again from its info hash. Real-Debrid refuses a second
    /// torrent of a hash the account holds, so the old one goes first; if the add then
    /// fails, the error carries the magnet link to add by hand.
    async fn readd_from_hash(&self, torrent: &str, info: &Torrent) -> ClientResult<Transfer> {
        if info.hash.is_empty() {
            return Err(ClientError::Refused(format!(
                "Real-Debrid gave no info hash for \"{}\", so it cannot be added again",
                info.filename
            )));
        }
        let magnet = format!("magnet:?xt=urn:btih:{}", info.hash.to_ascii_lowercase());
        self.delete_torrent(torrent).await?;
        // An error here is the add itself refused: a torrent Real-Debrid took is an
        // answer, even if it could not be started yet
        self.add_transfer(NewTransfer::link(&magnet, None))
            .await
            .map_err(|e| {
                ClientError::Refused(format!(
                    "The torrent \"{}\" was removed, but adding it again failed \
                     ({e}). Add it by hand: {magnet}",
                    info.filename
                ))
            })
    }

    async fn delete_torrent(&self, torrent: &str) -> ClientResult<()> {
        let gone = self
            .send(
                Method::DELETE,
                &format!("/torrents/delete/{torrent}"),
                &[],
                None,
                None,
            )
            .await;
        match gone {
            Ok(_) => {}
            // Already gone is what was asked for
            Err(e) if e.is_not_found() => {}
            Err(e) => return Err(e),
        }
        self.forget(torrent).await;
        Ok(())
    }
}

fn parse<T: serde::de::DeserializeOwned>(text: &str) -> ClientResult<T> {
    serde_json::from_str(text).map_err(|e| {
        ClientError::SerializationError(format!("Real-Debrid's answer was not understood: {e}"))
    })
}

impl Provider for RealDebrid {
    fn name(&self) -> &'static str {
        NAME
    }

    fn capabilities(&self) -> Capabilities {
        CAPABILITIES
    }

    fn id_prefix(&self) -> Option<&'static str> {
        Some(PREFIX)
    }

    fn set_ledger(&self, ledger: Arc<dyn Ledger>) -> bool {
        *self.ledger.write().unwrap_or_else(|e| e.into_inner()) = Some(ledger);
        true
    }

    /// A token the device sign-in held (the config handing back a renewed one) changes
    /// nothing. Any other token replaces the sign-in: it is no longer renewed, so the
    /// old sign-in is not written back over it.
    fn set_token(&self, token: String) -> bool {
        let token = token.trim().to_string();
        if locked(&self.issued).contains(&token) {
            return false;
        }
        let mut current = self.token.write().unwrap_or_else(|e| e.into_inner());
        if *current == token {
            return false;
        }
        *current = token;
        self.pasted.store(true, std::sync::atomic::Ordering::SeqCst);
        true
    }

    /// The account. Real-Debrid has no space measured in bytes, so the disk numbers
    /// are zero, which the storage checks read as "no quota".
    fn account(&self) -> BoxFuture<'_, ClientResult<AccountInfo>> {
        Box::pin(async {
            let user = self.user().await?;
            Ok(AccountInfo {
                user_id: user.id,
                username: user.username,
                mail: user.email,
                account_active: user.kind == "premium",
                disk: DiskInfo {
                    size: 0,
                    used: 0,
                    avail: 0,
                },
                can_create_sub_account: false,
                avatar_url: user.avatar,
            })
        })
    }

    /// Real-Debrid has no storage quota: the torrents running of the most allowed, and
    /// the days of premium left. The torrent count is left out when it cannot be asked.
    fn usage(&self) -> BoxFuture<'_, ClientResult<crate::Usage>> {
        Box::pin(async {
            let user = self.user().await?;
            let active: Option<ActiveCount> = self.get("/torrents/activeCount", &[]).await.ok();
            Ok(crate::Usage {
                quota: None,
                active_transfers: active.as_ref().map(|a| a.nb),
                transfer_limit: active.as_ref().map(|a| a.limit),
                premium_days: Some(user.premium.max(0) / 86_400),
            })
        })
    }

    /// Add a magnet link or a `.torrent` file and choose every file, so it starts. An
    /// http(s) link is refused: on Real-Debrid that is not a transfer.
    fn add_transfer<'a>(&'a self, new: NewTransfer<'a>) -> BoxFuture<'a, ClientResult<Transfer>> {
        Box::pin(async move {
            let added: Added =
                match &new.source {
                    TransferSource::Link(link) if link.starts_with("magnet:") => {
                        let sent = self
                            .send(
                                Method::POST,
                                "/torrents/addMagnet",
                                &[],
                                Some(&[("magnet", link)]),
                                None,
                            )
                            .await;
                        match sent {
                            Ok((_, _, text)) => parse(&text)?,
                            // The account already has this torrent: it is the answer
                            Err(e) if already_active(&e) => {
                                return match self.held(magnet_hash(link)).await {
                                    Some(transfer) => Ok(transfer),
                                    None => Err(e),
                                }
                            }
                            Err(e) => return Err(e),
                        }
                    }
                    TransferSource::Link(_) => return Err(ClientError::Refused(
                        "Real-Debrid takes a magnet link or a .torrent file here, not a web link"
                            .to_string(),
                    )),
                    TransferSource::Torrent { bytes, .. } => {
                        let (_, _, text) = self
                            .send(
                                Method::PUT,
                                "/torrents/addTorrent",
                                &[],
                                None,
                                Some(bytes.as_slice()),
                            )
                            .await?;
                        parse(&text)?
                    }
                };
            locked(&self.to_select).insert(added.id.clone());
            self.remember(&added.id).await;
            // Real-Debrid holds the torrent now: what fails after this is not a failed
            // add. The next look at the transfer list chooses its files.
            match self.start_added(&added.id).await {
                Ok(transfer) => Ok(transfer),
                Err(e) => {
                    warn!(torrent = %added.id, error = %e, "Added to Real-Debrid, but could not start it yet; trying again on the next sync");
                    self.as_transfer(&Torrent::added(&added.id), None)
                }
            }
        })
    }

    fn list_transfers(&self) -> BoxFuture<'_, ClientResult<Vec<Transfer>>> {
        Box::pin(async {
            let torrents = self.torrents().await?;
            let mut out = Vec::with_capacity(torrents.len());
            for torrent in &torrents {
                let info = if torrent.finished() {
                    match self.info(&torrent.id).await {
                        Ok(info) => Some(info),
                        Err(e) if e.is_not_found() => continue,
                        Err(e) => return Err(e),
                    }
                } else {
                    None
                };
                out.push(self.as_transfer(torrent, info.as_deref())?);
            }
            Ok(out)
        })
    }

    fn transfer(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<Transfer>> {
        Box::pin(async move {
            let Own::Torrent(torrent) = own(&id)? else {
                return Err(not_found());
            };
            let info = self.info(torrent).await?;
            self.as_transfer(&info, Some(&info))
        })
    }

    /// Remove torrents that have not finished. A finished torrent *is* its files on
    /// Real-Debrid, so cancelling one is refused: delete its files instead.
    fn cancel_transfers(&self, ids: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        Box::pin(async move {
            for id in &ids {
                let Own::Torrent(torrent) = own(id)? else {
                    return Err(not_found());
                };
                match self.info(torrent).await {
                    Ok(info) if info.finished() => {
                        return Err(ClientError::Refused(format!(
                            "\"{}\" is finished: on Real-Debrid removing it would delete its \
                             files. Delete the files instead.",
                            info.filename
                        )))
                    }
                    Ok(_) => self.delete_torrent(torrent).await?,
                    Err(e) if e.is_not_found() => {}
                    Err(e) => return Err(e),
                }
            }
            Ok(())
        })
    }

    /// The root (the number 0) lists every finished torrent: a folder, or the file
    /// itself when one file was chosen. A torrent's id lists what is at its top, and a
    /// folder id what is in that folder.
    fn list_files(&self, parent: RemoteId) -> BoxFuture<'_, ClientResult<FilesListResponse>> {
        Box::pin(async move {
            let (files, parent_entry) = if parent == 0 {
                let torrents = self.torrents().await?;
                locked(&self.infos).retain(|id, _| torrents.iter().any(|t| &t.id == id));
                let mut files = Vec::new();
                for torrent in torrents.iter().filter(|t| t.finished()) {
                    match self.info(&torrent.id).await {
                        Ok(info) if info.chosen().is_empty() => {}
                        Ok(info) => files.push(Self::root_entry(&info)),
                        Err(e) if e.is_not_found() => {}
                        Err(e) => return Err(e),
                    }
                }
                let mut root = entry(parent, "", 0, 0.into(), true);
                root.parent_id = None;
                (files, root)
            } else {
                let id = own(&parent)?;
                let torrent = match &id {
                    Own::Torrent(t) | Own::File(t, _) | Own::Dir(t, _) => *t,
                };
                let info = self.info(torrent).await?;
                if !info.finished() {
                    return Err(not_found());
                }
                let files = match &id {
                    Own::Torrent(_) => Self::children(&info, ""),
                    Own::Dir(_, n) => {
                        let dirs = info.dirs();
                        Self::children(&info, dirs.get(*n).ok_or_else(not_found)?)
                    }
                    // Nothing is inside a file
                    Own::File(..) => Vec::new(),
                };
                (files, Self::entry_in(&info, &id)?)
            };
            Ok(FilesListResponse {
                total: files.len() as i64,
                files,
                parent: parent_entry,
                cursor: None,
                partial: false,
            })
        })
    }

    fn file(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<FileEntry>> {
        Box::pin(async move {
            let id = own(&id)?;
            let torrent = match &id {
                Own::Torrent(t) | Own::File(t, _) | Own::Dir(t, _) => *t,
            };
            let info = self.info(torrent).await?;
            if !info.finished() {
                return Err(not_found());
            }
            Self::entry_in(&info, &id)
        })
    }

    fn download_link(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<String>> {
        Box::pin(async move {
            match own(&id)? {
                Own::File(torrent, n) => self.link(torrent, n).await,
                _ => Err(ClientError::InternalError(format!(
                    "{id} is a folder; only a file has a download link"
                ))),
            }
        })
    }

    /// A failed torrent is added again from its info hash, and the failed one removed
    /// (FR-014). See [`RealDebrid::readd_from_hash`].
    fn retry(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<Transfer>> {
        Box::pin(async move {
            let Own::Torrent(torrent) = own(&id)? else {
                return Err(not_found());
            };
            let info = self.info(torrent).await?;
            if status_of(&info.status).1.is_none() {
                return Err(ClientError::Refused(format!(
                    "\"{}\" has not failed; only a failed torrent is retried",
                    info.filename
                )));
            }
            self.readd_from_hash(torrent, &info).await
        })
    }

    /// A stalled torrent, in whatever state, is deleted and added again from its info
    /// hash (074). No status check: the caller has decided it is stuck.
    fn readd(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<Readded>> {
        Box::pin(async move {
            let Own::Torrent(torrent) = own(&id)? else {
                return Err(not_found());
            };
            let info = self.info(torrent).await?;
            let transfer = self.readd_from_hash(torrent, &info).await?;
            Ok(Readded {
                old_id: id,
                transfer,
            })
        })
    }

    /// The finished torrents' names, and the names of the folders and files inside
    /// them, that hold every word of `query` (FR-016). One list of the torrents; each
    /// finished torrent's page is asked for once and then kept.
    fn search<'a>(
        &'a self,
        query: &'a str,
        limit: u32,
    ) -> BoxFuture<'a, ClientResult<Vec<FileEntry>>> {
        Box::pin(async move {
            let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
            if words.is_empty() {
                return Ok(Vec::new());
            }
            let matches = |name: &str| {
                let name = name.to_lowercase();
                words.iter().all(|w| name.contains(w.as_str()))
            };
            let limit = limit as usize;
            let mut found = Vec::new();
            for torrent in self.torrents().await?.iter().filter(|t| t.finished()) {
                let info = match self.info(&torrent.id).await {
                    Ok(info) => info,
                    Err(e) if e.is_not_found() => continue,
                    Err(e) => return Err(e),
                };
                if info.chosen().is_empty() {
                    continue;
                }
                let mut entries = vec![Self::root_entry(&info)];
                if info.chosen().len() > 1 {
                    for n in 0..info.dirs().len() {
                        entries.extend(Self::entry_in(&info, &Own::Dir(&info.id, n)).ok());
                    }
                    for file in info.chosen() {
                        entries.extend(Self::entry_in(&info, &Own::File(&info.id, file.id)).ok());
                    }
                }
                for entry in entries.into_iter().filter(|e| matches(&e.name)) {
                    if found.len() >= limit {
                        return Ok(found);
                    }
                    found.push(entry);
                }
            }
            Ok(found)
        })
    }

    /// A plain GET: the link is its own permission, and the account's token is never
    /// sent to the download host
    fn download_request(&self, link: &str) -> ClientResult<reqwest::RequestBuilder> {
        Ok(self.downloads.get(link))
    }

    fn download_client(&self) -> &reqwest::Client {
        &self.downloads
    }

    /// Real-Debrid deletes a whole torrent and nothing smaller.
    ///
    /// - A torrent's id (its folder): the torrent is deleted.
    /// - A file's id: the file is marked. Once every chosen file of its torrent is
    ///   marked (at once for a one-file torrent), the torrent is deleted. Until then
    ///   the file stays on Real-Debrid and the call fails, saying how many files the
    ///   torrent still waits for. The marks are kept in the ledger when there is one,
    ///   and in memory otherwise.
    /// - A folder inside a torrent: refused.
    ///
    /// Every torrent that can be deleted is, before an error for the rest is returned.
    fn delete_files(&self, ids: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        Box::pin(async move {
            // Marks that cannot be read only delay a delete: never a reason to fail it
            let _ = self.load().await;
            let ledger = self.ledger();
            let mut whole: Vec<String> = Vec::new();
            let mut touched: Vec<String> = Vec::new();
            for id in &ids {
                match own(id)? {
                    Own::Torrent(t) => whole.push(t.to_string()),
                    Own::File(t, n) => {
                        let new = locked(&self.marked)
                            .entry(t.to_string())
                            .or_default()
                            .insert(n);
                        if let (true, Some(ledger)) = (new, &ledger) {
                            if let Err(e) = ledger.mark(NAME, t, n).await {
                                warn!(torrent = t, file = n, error = %e, "Could not save that a file is done");
                            }
                        }
                        if !touched.iter().any(|x| x == t) {
                            touched.push(t.to_string());
                        }
                    }
                    Own::Dir(..) => {
                        return Err(ClientError::Refused(
                            "Real-Debrid cannot delete a folder inside a torrent, only the whole \
                             torrent"
                                .to_string(),
                        ))
                    }
                }
            }
            let mut kept: Option<String> = None;
            for torrent in touched {
                if whole.contains(&torrent) {
                    continue;
                }
                let info = match self.info(&torrent).await {
                    Ok(info) => info,
                    Err(e) if e.is_not_found() => {
                        self.forget(&torrent).await;
                        continue;
                    }
                    Err(e) => return Err(e),
                };
                // An unfinished torrent has no chosen files yet: nothing is done
                if !info.finished() || info.chosen().is_empty() {
                    kept.get_or_insert(format!(
                        "Real-Debrid deletes a whole torrent only: \"{}\" has not finished, so \
                         it stays",
                        info.filename
                    ));
                    continue;
                }
                let left = {
                    let marked = locked(&self.marked);
                    let marks = marked.get(&torrent);
                    info.chosen()
                        .iter()
                        .filter(|f| !marks.is_some_and(|m| m.contains(&f.id)))
                        .count()
                };
                if left == 0 {
                    whole.push(torrent);
                } else {
                    kept.get_or_insert(format!(
                        "Real-Debrid deletes a whole torrent only: \"{}\" stays until its other {left} \
                         file(s) are deleted too",
                        info.filename
                    ));
                }
            }
            for torrent in &whole {
                self.delete_torrent(torrent).await?;
            }
            match kept {
                Some(why) => Err(ClientError::Refused(why)),
                None => Ok(()),
            }
        })
    }
}

/// Check a pasted token: the account's user name when Real-Debrid accepts it
pub async fn check_token(token: &str, base: Option<&str>) -> ClientResult<AccountInfo> {
    let provider = match base {
        Some(base) => RealDebrid::with_base_url(token.to_string(), base),
        None => RealDebrid::new(token.to_string()),
    };
    provider.account().await
}

#[cfg(test)]
mod tests;
