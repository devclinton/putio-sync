//! `[search]`: release search through the user's own Prowlarr or Jackett (feature 068)
//!
//! Off until `url` is set. putio-sync holds no indexers: it asks the Torznab feed of the
//! server named here, with that server's API key. The key is a secret: it is masked in
//! the API and the settings export, kept out of `Debug` output and logs, and only ever
//! sent to the server at `url`. Every key here is read on each search, so a change
//! applies at once (nothing in [`crate::restart::RESTART_ONLY`]).

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::hooks::MASK;

/// The environment variable that overrides `api_key`
pub const KEY_VAR: &str = "PUTIO_SYNC_SEARCH_API_KEY";

/// Longest wait for the server, in seconds
pub const MAX_TIMEOUT_SECS: u64 = 120;
/// Most results one search returns
pub const MAX_LIMIT: usize = 100;

/// Which program serves the Torznab feed. Both speak the same API; the kind only picks
/// the name shown and the hint for the feed address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchKind {
    /// Prowlarr: one feed per indexer, at `/{id}/api`
    #[default]
    Prowlarr,
    /// Jackett: `/api/v2.0/indexers/{name}/results/torznab`
    Jackett,
}

impl SearchKind {
    /// The name people know the program by
    pub fn label(self) -> &'static str {
        match self {
            SearchKind::Prowlarr => "Prowlarr",
            SearchKind::Jackett => "Jackett",
        }
    }

    /// What a feed address of this kind looks like
    pub fn url_hint(self) -> &'static str {
        match self {
            SearchKind::Prowlarr => "http://prowlarr.lan:9696/1/api",
            SearchKind::Jackett => "http://jackett.lan:9117/api/v2.0/indexers/all/results/torznab",
        }
    }
}

/// `[search]`
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(default)]
pub struct SearchConfig {
    /// The program that serves the feed: `prowlarr` or `jackett`.
    pub kind: SearchKind,
    /// The Torznab feed address, for example `http://prowlarr.lan:9696/1/api` (Prowlarr,
    /// one indexer) or `http://jackett.lan:9117/api/v2.0/indexers/all/results/torznab`
    /// (Jackett, all indexers). Empty turns release search off.
    pub url: String,
    /// The server's API key. Sent to that server only.
    pub api_key: String,
    /// Seconds to wait for the server, from 1 to 120.
    pub timeout_secs: u64,
    /// Most results a search shows, from 1 to 100.
    pub limit: usize,
}

impl Default for SearchConfig {
    fn default() -> Self {
        Self {
            kind: SearchKind::default(),
            url: String::new(),
            api_key: String::new(),
            timeout_secs: 15,
            limit: 50,
        }
    }
}

impl fmt::Debug for SearchConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let key = if self.api_key.is_empty() {
            ""
        } else {
            "<redacted>"
        };
        f.debug_struct("SearchConfig")
            .field("kind", &self.kind)
            .field("url", &crate::redact::url(&self.url))
            .field("api_key", &key)
            .field("timeout_secs", &self.timeout_secs)
            .field("limit", &self.limit)
            .finish()
    }
}

impl SearchConfig {
    /// Nothing changed from the default (the section is left out when saving)
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Whether a server is set: with no `url` no route, command or check does any work
    pub fn is_configured(&self) -> bool {
        !self.url.trim().is_empty()
    }

    /// The key to send: the env override, else the configured one
    pub fn effective_api_key(&self) -> String {
        std::env::var(KEY_VAR)
            .ok()
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| self.api_key.clone())
    }

    /// Trim the text fields and check them
    pub fn normalize(&mut self) -> CoreResult<()> {
        self.url = self.url.trim().to_string();
        self.api_key = self.api_key.trim().to_string();
        let bad = |what: String| Err(CoreError::ConfigError(what));
        if !(1..=MAX_TIMEOUT_SECS).contains(&self.timeout_secs) {
            return bad(format!(
                "search timeout_secs must be from 1 to {MAX_TIMEOUT_SECS}, got {}",
                self.timeout_secs
            ));
        }
        if !(1..=MAX_LIMIT).contains(&self.limit) {
            return bad(format!(
                "search limit must be from 1 to {MAX_LIMIT}, got {}",
                self.limit
            ));
        }
        if self.url.is_empty() {
            return Ok(());
        }
        let parsed = match reqwest::Url::parse(&self.url) {
            Ok(parsed) => parsed,
            Err(_) => return bad("search url is not a valid address".to_string()),
        };
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return bad("search url must start with http:// or https://".to_string());
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return bad("search url must not hold a user name or password".to_string());
        }
        // The key has its own setting, which is masked; one in the address would be shown
        if parsed
            .query_pairs()
            .any(|(name, _)| name.eq_ignore_ascii_case("apikey"))
        {
            return bad(
                "search url must not hold the API key; put it in api_key instead".to_string(),
            );
        }
        if parsed.fragment().is_some() {
            return bad("search url must not have a # part".to_string());
        }
        Ok(())
    }

    /// Check without changing anything
    pub fn validate(&self) -> CoreResult<()> {
        self.clone().normalize()
    }

    /// A copy with the key replaced by [`MASK`]
    pub fn masked(&self) -> Self {
        let mut c = self.clone();
        if !c.api_key.is_empty() {
            c.api_key = MASK.to_string();
        }
        c
    }

    /// Put the stored key back where `self` carries [`MASK`]. The stored key comes back
    /// only for the stored server (scheme, host and port); with another server it stays
    /// masked. Use [`Self::try_unmasked`] to refuse instead.
    pub fn unmasked(self, current: &SearchConfig) -> Self {
        match self.clone().try_unmasked(current) {
            Ok(done) => done,
            Err(_) => self,
        }
    }

    /// Like [`Self::unmasked`], but a masked key with a changed server is an error: the
    /// stored key never follows a new destination
    pub fn try_unmasked(mut self, current: &SearchConfig) -> Result<Self, String> {
        if self.api_key == MASK {
            if !current.api_key.is_empty() && !crate::hooks::same_origin(&self.url, &current.url) {
                return Err(crate::hooks::retype_message("API key"));
            }
            self.api_key = current.api_key.clone();
        }
        Ok(self)
    }

    /// The key, for the log redactor; empty when there is none
    pub fn secret_values(&self) -> Vec<String> {
        let mut out = vec![self.effective_api_key(), self.api_key.clone()];
        out.retain(|v| !v.is_empty());
        out.dedup();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn set(url: &str) -> SearchConfig {
        SearchConfig {
            url: url.to_string(),
            api_key: "torznab-key-1".to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn a_config_without_the_section_is_off_and_saves_without_it() {
        let config: Config = toml::from_str("[download]\nworkers = 2\n").unwrap();
        assert!(!config.search.is_configured());
        assert!(config.search.validate().is_ok());
        let saved = toml::to_string(&config).unwrap();
        assert!(!saved.contains("[search]"), "{saved}");
    }

    #[test]
    fn the_section_reads_both_kinds() {
        let config: Config = toml::from_str(
            "[search]\nkind = \"jackett\"\nurl = \"http://j.lan:9117/api/v2.0/indexers/all/results/torznab\"\napi_key = \"k\"\n",
        )
        .unwrap();
        assert_eq!(config.search.kind, SearchKind::Jackett);
        assert!(config.search.is_configured());
        assert_eq!(config.search.timeout_secs, 15);
        assert_eq!(config.search.limit, 50);
        assert!(config.validate().is_ok());
        assert!(toml::from_str::<Config>("[search]\nkind = \"other\"\n").is_err());
    }

    #[test]
    fn bad_addresses_and_ranges_are_refused() {
        for url in [
            "prowlarr.lan:9696/1/api",
            "ftp://prowlarr.lan/1/api",
            "http://user:pw@prowlarr.lan/1/api",
            "http://prowlarr.lan/1/api?apikey=abc",
            "http://prowlarr.lan/1/api?APIKEY=abc",
            "http://prowlarr.lan/1/api#x",
        ] {
            assert!(set(url).validate().is_err(), "{url}");
        }
        assert!(set("http://prowlarr.lan:9696/1/api").validate().is_ok());
        assert!(set(" https://p.example/1/api ").validate().is_ok());
        let mut c = set("http://p.lan/1/api");
        c.timeout_secs = 0;
        assert!(c.validate().is_err());
        c.timeout_secs = 121;
        assert!(c.validate().is_err());
        c.timeout_secs = 15;
        c.limit = 0;
        assert!(c.validate().is_err());
        c.limit = 101;
        assert!(c.validate().is_err());
    }

    #[test]
    fn an_error_never_quotes_the_address() {
        let err = set("http://prowlarr.lan/1/api?apikey=sekrit-in-url")
            .validate()
            .unwrap_err()
            .to_string();
        assert!(!err.contains("sekrit"), "{err}");
    }

    #[test]
    fn debug_never_prints_the_key_or_the_path() {
        let text = format!("{:?}", set("http://prowlarr.lan:9696/1/api"));
        assert!(!text.contains("torznab-key-1"), "{text}");
        assert!(!text.contains("/1/api"), "{text}");
        assert!(text.contains("<redacted>"));
    }

    #[test]
    fn mask_and_unmask_keep_the_key_for_the_same_server_only() {
        let stored = set("http://prowlarr.lan:9696/1/api");
        let shown = stored.masked();
        assert_eq!(shown.api_key, MASK);
        assert_eq!(shown.clone().unmasked(&stored).api_key, "torznab-key-1");
        // Another feed on the same server keeps the key
        let mut same = shown.clone();
        same.url = "http://prowlarr.lan:9696/2/api".to_string();
        assert_eq!(same.try_unmasked(&stored).unwrap().api_key, "torznab-key-1");
        // Another server does not get it
        let mut moved = shown.clone();
        moved.url = "http://evil.example/1/api".to_string();
        assert!(moved.clone().try_unmasked(&stored).is_err());
        assert_eq!(moved.unmasked(&stored).api_key, MASK);
        // A typed key is kept; an empty config masks to empty
        let mut typed = shown;
        typed.api_key = "new".to_string();
        assert_eq!(typed.unmasked(&stored).api_key, "new");
        assert_eq!(SearchConfig::default().masked().api_key, "");
    }

    #[test]
    fn the_key_is_a_secret_value() {
        assert_eq!(
            set("http://p.lan/1/api").secret_values(),
            vec!["torznab-key-1".to_string()]
        );
        assert!(SearchConfig::default().secret_values().is_empty());
    }
}
