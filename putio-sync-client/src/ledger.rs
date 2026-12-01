//! What a provider keeps about its torrents across restarts (feature 071, FR-018)
//!
//! Real-Debrid has no folder of its own for putio-sync, so which torrents putio-sync
//! added, and which of their files are downloaded and only wait for the rest, would be
//! lost on a restart. A [`Ledger`] keeps them; the database implements it, and the
//! program that opens the database hands it to the provider with
//! [`crate::Provider::set_ledger`]. A provider without one keeps them in memory.

use crate::ClientResult;
use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// What a ledger holds for one provider
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Kept {
    /// Torrents putio-sync added (or was asked to add and found already there)
    pub ours: HashSet<String>,
    /// Per torrent, the files whose delete was asked for while others still wait
    pub marks: HashMap<String, HashSet<i64>>,
}

/// Where a provider keeps [`Kept`]. Every call names the provider, so one ledger serves
/// several.
pub trait Ledger: Send + Sync {
    /// Everything kept for `provider`
    fn load<'a>(&'a self, provider: &'a str) -> BoxFuture<'a, ClientResult<Kept>>;

    /// putio-sync added `torrent`
    fn added<'a>(&'a self, provider: &'a str, torrent: &'a str) -> BoxFuture<'a, ClientResult<()>>;

    /// The delete of `file` of `torrent` was asked for
    fn mark<'a>(
        &'a self,
        provider: &'a str,
        torrent: &'a str,
        file: i64,
    ) -> BoxFuture<'a, ClientResult<()>>;

    /// `torrent` is gone: drop it and its marks
    fn forget<'a>(&'a self, provider: &'a str, torrent: &'a str)
        -> BoxFuture<'a, ClientResult<()>>;
}

/// What to do with the torrents an account already held, or gets from elsewhere
/// (`[providers.real-debrid] existing`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Existing {
    /// Leave them alone: only the torrents putio-sync added are listed and downloaded.
    /// A ledger keeps which those are across a restart; without one, only those this
    /// process added are listed, never every torrent.
    Ignore,
    /// List and download every torrent of the account
    #[default]
    Download,
}

impl Existing {
    /// The value as the config file spells it
    pub fn as_str(self) -> &'static str {
        match self {
            Existing::Ignore => "ignore",
            Existing::Download => "download",
        }
    }
}

/// A ledger in memory, for tests
#[derive(Debug, Default)]
pub struct MemoryLedger {
    kept: std::sync::Mutex<HashMap<String, Kept>>,
}

impl MemoryLedger {
    /// What is kept for `provider` now
    pub fn kept(&self, provider: &str) -> Kept {
        self.kept
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(provider)
            .cloned()
            .unwrap_or_default()
    }

    fn with<T>(&self, provider: &str, f: impl FnOnce(&mut Kept) -> T) -> T {
        let mut all = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        f(all.entry(provider.to_string()).or_default())
    }
}

impl Ledger for MemoryLedger {
    fn load<'a>(&'a self, provider: &'a str) -> BoxFuture<'a, ClientResult<Kept>> {
        Box::pin(async move { Ok(self.kept(provider)) })
    }

    fn added<'a>(&'a self, provider: &'a str, torrent: &'a str) -> BoxFuture<'a, ClientResult<()>> {
        Box::pin(async move {
            self.with(provider, |k| k.ours.insert(torrent.to_string()));
            Ok(())
        })
    }

    fn mark<'a>(
        &'a self,
        provider: &'a str,
        torrent: &'a str,
        file: i64,
    ) -> BoxFuture<'a, ClientResult<()>> {
        Box::pin(async move {
            self.with(provider, |k| {
                k.marks.entry(torrent.to_string()).or_default().insert(file)
            });
            Ok(())
        })
    }

    fn forget<'a>(
        &'a self,
        provider: &'a str,
        torrent: &'a str,
    ) -> BoxFuture<'a, ClientResult<()>> {
        Box::pin(async move {
            self.with(provider, |k| {
                k.ours.remove(torrent);
                k.marks.remove(torrent);
            });
            Ok(())
        })
    }
}
