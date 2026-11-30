//! Release search through the user's own Prowlarr or Jackett (feature 068)
//!
//! putio-sync holds no indexers. [`Torznab`] asks the Torznab feed named in `[search]`
//! and nothing else: every request it makes, the download of a result's .torrent
//! included, goes to that feed's own scheme, host and port. A result that names another
//! host is never fetched ([`SearchError::OtherHost`]), so a hostile indexer cannot point
//! putio-sync at an address of its choosing.
//!
//! The API key goes to that server only, as the `apikey` parameter Torznab defines. It
//! is never logged and no error here holds a URL. The cloud provider's credentials are
//! not known to this module at all: the client is built here with no default headers.
//!
//! - [`parse`]: reading the XML answers
//! - [`Torznab::caps`], [`Torznab::search`]: the two requests
//! - [`Torznab::resolve`]: turning a result into what a provider can take, a magnet or
//!   the bytes of a .torrent
//! - [`verdict`]: the 042 release check of one result

pub mod parse;

use std::time::Duration;

use putio_sync_core::net_guard::{self, GuardedResolver, Reach};
use putio_sync_core::redact;
use putio_sync_core::search::SearchConfig;
use reqwest::header::CONTENT_LENGTH;
use reqwest::{redirect, StatusCode, Url};
use tokio::time::Instant;
use tracing::debug;

use crate::fetch::{self, FetchError, Fetched};
use crate::lookup::Lookup;
use crate::rule::{self, Policy, Reason, Stage, Verdict};
use crate::{magnet, metainfo, Prechecker};

pub use parse::{Caps, ParseError, Release};

/// Largest answer read from the server
pub const MAX_ANSWER_BYTES: usize = 5 * 1024 * 1024;
/// Longest query sent, in characters
pub const MAX_QUERY_CHARS: usize = 200;
/// Most categories sent with one search
pub const MAX_CATEGORIES: usize = 20;
/// Redirects followed on the server's own origin
const MAX_REDIRECTS: usize = 5;

/// The server may be this machine or one on the LAN: the user named it. Cloud metadata
/// and unspecified addresses stay refused.
const REACH: Reach = Reach::Local;

/// Why a search, a check of the server or a result's download failed. No message holds
/// an address, a key or the server's own words (but for a Torznab error's short
/// description).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SearchError {
    #[error("release search is not set up")]
    NotConfigured,
    #[error("the search server's address is not valid")]
    BadUrl,
    #[error("the search server could not be reached")]
    Unreachable,
    #[error("the search server did not answer in time")]
    Timeout,
    #[error("the search server answered HTTP {0}")]
    Status(u16),
    #[error("the search server refused the API key")]
    Key,
    #[error("the search server's answer was too large")]
    TooLarge,
    #[error("{0}")]
    Parse(#[from] ParseError),
    /// The result's download link is on another host than the search server
    #[error("the result's download link is not on the search server, so it was not fetched")]
    OtherHost,
    /// The server sent the download to another address
    #[error(
        "the search server redirected the download to another address, so it was not followed"
    )]
    Redirected,
    #[error("the result has no magnet link and no download link")]
    NoSource,
    #[error("the download is larger than a .torrent file may be")]
    TorrentTooLarge,
    #[error("the download is not a .torrent file or a magnet link")]
    NotTorrent,
    #[error("the result's .torrent could not be fetched from the search server")]
    Fetch,
}

/// What a result is added as
#[derive(Clone, PartialEq, Eq)]
pub enum Source {
    /// A magnet link with a valid info hash
    Magnet(String),
    /// The bytes of a valid .torrent file
    Torrent(Vec<u8>),
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Source::Magnet(_) => f.write_str("Magnet"),
            Source::Torrent(bytes) => write!(f, "Torrent({} bytes)", bytes.len()),
        }
    }
}

/// How a result would be added, known without a request
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    /// Its own magnet link
    Magnet,
    /// A magnet built from its info hash
    Hash,
    /// Its download link on the search server, fetched when it is added
    Link,
    /// Its download link is on another host: never fetched
    OtherHost,
    /// Nothing to add it by
    Nothing,
}

impl Via {
    pub fn as_str(self) -> &'static str {
        match self {
            Via::Magnet => "magnet",
            Via::Hash => "hash",
            Via::Link => "link",
            Via::OtherHost => "other_host",
            Via::Nothing => "none",
        }
    }

    /// Whether the result can be added at all
    pub fn addable(self) -> bool {
        matches!(self, Via::Magnet | Via::Hash | Via::Link)
    }
}

/// What to search for
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    /// Torznab category ids; empty for all
    pub categories: Vec<u32>,
}

/// The 042 release check of one result
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    /// `[precheck]` is off for this folder
    Off,
    /// The files are what the folder wants
    Passed,
    /// They are not; under `dry_run` the result can still be added
    Rejected(Reason),
    /// No file list could be had (a magnet no cache knows); `why` is the lookup's result
    Unknown(&'static str),
}

impl Check {
    pub fn as_str(&self) -> &'static str {
        match self {
            Check::Off => "off",
            Check::Passed => "passed",
            Check::Rejected(_) => "rejected",
            Check::Unknown(_) => "unknown",
        }
    }

    /// The reason in words, for a rejection
    pub fn message(&self) -> Option<String> {
        match self {
            Check::Rejected(reason) => Some(reason.message(Stage::Before)),
            _ => None,
        }
    }
}

/// The scheme, host and port of a URL
fn origin(url: &Url) -> (String, String, Option<u16>) {
    (
        url.scheme().to_string(),
        url.host_str().unwrap_or_default().to_ascii_lowercase(),
        url.port_or_known_default(),
    )
}

/// A client for one configured Torznab feed
pub struct Torznab {
    http: reqwest::Client,
    feed: Url,
    key: String,
    timeout: Duration,
    limit: usize,
}

impl std::fmt::Debug for Torznab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Torznab")
            .field("server", &self.server())
            .field("limit", &self.limit)
            .finish()
    }
}

impl Torznab {
    /// The client for `[search]`. [`SearchError::NotConfigured`] when no server is set.
    pub fn new(config: &SearchConfig) -> Result<Self, SearchError> {
        if !config.is_configured() {
            return Err(SearchError::NotConfigured);
        }
        config.validate().map_err(|_| SearchError::BadUrl)?;
        let feed = Url::parse(config.url.trim()).map_err(|_| SearchError::BadUrl)?;
        let home = origin(&feed);
        // A redirect is followed only on the server's own origin; one to a magnet link
        // stops there, for the caller to read
        let policy = redirect::Policy::custom(move |attempt| {
            if attempt.url().scheme() == "magnet" {
                attempt.stop()
            } else if attempt.previous().len() > MAX_REDIRECTS || origin(attempt.url()) != home {
                attempt.error(FetchError::Redirects)
            } else {
                attempt.follow()
            }
        });
        let http = reqwest::Client::builder()
            .redirect(policy)
            .referer(false)
            .dns_resolver(std::sync::Arc::new(GuardedResolver::new(REACH)))
            .build()
            .map_err(|_| SearchError::Unreachable)?;
        Ok(Self {
            http,
            feed,
            key: config.effective_api_key(),
            timeout: Duration::from_secs(config.timeout_secs),
            limit: config.limit,
        })
    }

    /// The server as it may be shown and logged: scheme, host and port only
    pub fn server(&self) -> String {
        redact::url(self.feed.as_str())
    }

    /// Most results a search returns
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// Whether `url` is on the search server's scheme, host and port
    pub fn same_origin(&self, url: &str) -> bool {
        Url::parse(url).is_ok_and(|u| origin(&u) == origin(&self.feed))
    }

    /// How `release` would be added
    pub fn via(&self, release: &Release) -> Via {
        if release.magnet.is_some() {
            Via::Magnet
        } else if release.info_hash.is_some() {
            Via::Hash
        } else {
            match release.link.as_deref() {
                Some(link) if self.same_origin(link) => Via::Link,
                Some(_) => Via::OtherHost,
                None => Via::Nothing,
            }
        }
    }

    /// The feed address with the function, its parameters and the key
    fn request_url(&self, params: &[(&str, &str)]) -> Url {
        let mut url = self.feed.clone();
        {
            let mut pairs = url.query_pairs_mut();
            for (name, value) in params {
                pairs.append_pair(name, value);
            }
            if !self.key.is_empty() {
                pairs.append_pair("apikey", &self.key);
            }
        }
        url
    }

    /// GET one Torznab function and return the body as text, within the timeout and
    /// the size cap
    async fn get(&self, params: &[(&str, &str)]) -> Result<String, SearchError> {
        let url = self.request_url(params);
        // An address written as numbers never reaches the resolver's guard
        if net_guard::check_url(&url, REACH).is_err() {
            return Err(SearchError::Unreachable);
        }
        let deadline = Instant::now() + self.timeout;
        let read = async {
            let mut response = self.http.get(url).send().await.map_err(|e| {
                if e.is_timeout() {
                    SearchError::Timeout
                } else if e.is_redirect() {
                    SearchError::Redirected
                } else {
                    SearchError::Unreachable
                }
            })?;
            let status = response.status();
            if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
                return Err(SearchError::Key);
            }
            if !status.is_success() {
                return Err(SearchError::Status(status.as_u16()));
            }
            let declared = response
                .headers()
                .get(CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<usize>().ok());
            if declared.is_some_and(|n| n > MAX_ANSWER_BYTES) {
                return Err(SearchError::TooLarge);
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| SearchError::Unreachable)?
            {
                if bytes.len() + chunk.len() > MAX_ANSWER_BYTES {
                    return Err(SearchError::TooLarge);
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        };
        let result = tokio::time::timeout_at(deadline, read)
            .await
            .unwrap_or(Err(SearchError::Timeout));
        if let Err(e) = &result {
            debug!(server = %self.server(), error = %e, "Search server request failed");
        }
        result
    }

    /// Ask the server what it offers (`t=caps`): the check that it is there, speaks
    /// Torznab and takes the key
    pub async fn caps(&self) -> Result<Caps, SearchError> {
        let body = self.get(&[("t", "caps")]).await?;
        parse::parse_caps(&body).map_err(key_or_parse)
    }

    /// Search (`t=search`); at most [`Torznab::limit`] results, in the server's order
    pub async fn search(&self, query: &Query) -> Result<Vec<Release>, SearchError> {
        let text: String = query.text.trim().chars().take(MAX_QUERY_CHARS).collect();
        let limit = self.limit.to_string();
        let categories = query
            .categories
            .iter()
            .take(MAX_CATEGORIES)
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let mut params = vec![("t", "search"), ("q", text.as_str()), ("limit", &limit)];
        if !categories.is_empty() {
            params.push(("cat", &categories));
        }
        let body = self.get(&params).await?;
        let found = parse::parse_search(&body, self.limit).map_err(key_or_parse)?;
        debug!(server = %self.server(), results = found.len(), "Search answered");
        Ok(found)
    }

    /// Fetch a result's download link from the search server: the bytes of its .torrent,
    /// or the magnet link the server redirects to. A link on another host is refused
    /// before any request, and a redirect off the server is not followed.
    async fn download(&self, link: &str) -> Result<Source, SearchError> {
        if !self.same_origin(link) {
            return Err(SearchError::OtherHost);
        }
        let deadline = Instant::now() + self.timeout;
        match fetch::fetch_with(&self.http, link, deadline, REACH).await {
            Ok(Fetched::Magnet(link)) => magnet::from_magnet(&link)
                .map(|_| Source::Magnet(link))
                .ok_or(SearchError::NotTorrent),
            Ok(Fetched::Torrent(bytes)) => metainfo::info_hash(&bytes)
                .map(|_| Source::Torrent(bytes))
                .ok_or(SearchError::NotTorrent),
            Err(FetchError::TooLarge) => Err(SearchError::TorrentTooLarge),
            Err(FetchError::Timeout) => Err(SearchError::Timeout),
            Err(FetchError::Redirects) => Err(SearchError::Redirected),
            Err(_) => Err(SearchError::Fetch),
        }
    }

    /// What to hand the provider for `release`: its magnet, else a magnet built from its
    /// info hash, else what its download link on the search server gives. Only the last
    /// makes a request, and on Prowlarr that request counts as a grab.
    pub async fn resolve(&self, release: &Release) -> Result<Source, SearchError> {
        match self.via(release) {
            Via::Magnet => Ok(Source::Magnet(release.magnet.clone().unwrap_or_default())),
            Via::Hash => Ok(Source::Magnet(magnet_for(
                release.info_hash.as_deref().unwrap_or_default(),
                &release.title,
            ))),
            Via::Link => {
                self.download(release.link.as_deref().unwrap_or_default())
                    .await
            }
            Via::OtherHost => Err(SearchError::OtherHost),
            Via::Nothing => Err(SearchError::NoSource),
        }
    }
}

/// A Torznab error that says the key is wrong reads as [`SearchError::Key`]
fn key_or_parse(e: ParseError) -> SearchError {
    if e.is_key() {
        SearchError::Key
    } else {
        SearchError::Parse(e)
    }
}

/// A magnet link for `hash` (40 hex characters) named `title`
pub fn magnet_for(hash: &str, title: &str) -> String {
    let base = format!("magnet:?xt=urn:btih:{}", hash.to_ascii_lowercase());
    match Url::parse(&base) {
        Ok(mut url) if !title.trim().is_empty() => {
            url.query_pairs_mut().append_pair("dn", title.trim());
            url.to_string()
        }
        _ => base,
    }
}

/// The 042 check of `source` under `policy`, with no logging or counting. A .torrent is
/// judged from its own file list. A magnet is looked up by hash in the caches `[precheck]`
/// names, within `limit`; a miss is [`Check::Unknown`], never a rejection.
pub async fn verdict(
    prechecker: &Prechecker,
    policy: &Policy,
    source: &Source,
    limit: Duration,
) -> Check {
    if !policy.enabled {
        return Check::Off;
    }
    let verdict = match source {
        Source::Torrent(bytes) => Prechecker::check_bytes(bytes, policy).verdict,
        Source::Magnet(link) => {
            let Some((hash, _)) = magnet::from_magnet(link) else {
                return Check::Unknown("invalid");
            };
            match prechecker.lookup(&hash, limit).await {
                Lookup::Found { meta, .. } => rule::evaluate(policy, &meta.files),
                Lookup::Missed(missed) => return Check::Unknown(missed.as_str()),
            }
        }
    };
    match verdict {
        Verdict::Pass { .. } => Check::Passed,
        Verdict::Reject(reason) => Check::Rejected(reason),
    }
}
