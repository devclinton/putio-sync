//! A stand-in provider for tests (feature 069)
//!
//! [`FakeProvider`] is everything Put.io is not: its ids are text (`fake:…`), it has no
//! folders, its links run out, and it has almost none of the optional features. Tests
//! use it to show that the gates answer "not available" and that a file with a text id
//! is queued and downloaded.
//!
//! It is compiled only for tests (the `testing` cargo feature, switched on from
//! `[dev-dependencies]`), and it is not in [`crate::PROVIDERS`], so no config can
//! choose it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use futures_util::future::BoxFuture;

use crate::{
    AccountInfo, Capabilities, ClientError, ClientResult, DiskInfo, FileEntry, FilesListResponse,
    NewTransfer, Provider, RemoteId, Transfer,
};

/// The provider name in a [`FakeProvider`] id
pub const FAKE: &str = "fake";

/// What a [`FakeProvider`] can do: search, and nothing else
pub const FAKE_CAPABILITIES: Capabilities = Capabilities {
    folders: false,
    move_rename: false,
    save_into_folder: false,
    subtitle_lookup: false,
    mp4_conversion: false,
    search: true,
    retry_transfer: false,
    readd: false,
    clean_transfers: false,
    transfer_callback: false,
    upload: false,
    torrent_file: false,
    authenticated_downloads: false,
    lasting_links: false,
};

/// A cloud account that is not Put.io, with its files in memory
pub struct FakeProvider {
    files: Mutex<Vec<FileEntry>>,
    deleted: Mutex<Vec<RemoteId>>,
    links_asked: AtomicUsize,
    base: String,
    http: reqwest::Client,
}

/// The id `fake:<id>`
pub fn fake_id(id: &str) -> RemoteId {
    RemoteId::text(FAKE, id).expect("a valid fake id")
}

fn entry(id: RemoteId, name: &str, size: i64) -> FileEntry {
    FileEntry {
        id,
        name: name.to_string(),
        size,
        file_type: "VIDEO".to_string(),
        parent_id: None,
        content_type: None,
        created_at: None,
        first_accessed_at: None,
        is_folder: false,
        is_shared: false,
        screenshot: None,
        opensubtitles_hash: None,
        crc32: None,
        extension: None,
        sort_by: None,
    }
}

impl FakeProvider {
    /// An empty account whose download links are under `base` (a test's mock server)
    pub fn new(base: impl Into<String>) -> Self {
        Self {
            files: Mutex::new(Vec::new()),
            deleted: Mutex::new(Vec::new()),
            links_asked: AtomicUsize::new(0),
            base: base.into(),
            http: reqwest::Client::new(),
        }
    }

    /// Add a file called `name` with the id `fake:<id>`
    pub fn with_file(self, id: &str, name: &str, size: i64) -> Self {
        self.files
            .lock()
            .unwrap()
            .push(entry(fake_id(id), name, size));
        self
    }

    /// The ids deleted so far
    pub fn deleted(&self) -> Vec<RemoteId> {
        self.deleted.lock().unwrap().clone()
    }

    /// How many download links were asked for
    pub fn links_asked(&self) -> usize {
        self.links_asked.load(Ordering::SeqCst)
    }

    /// The path of the `n`th link asked for the file `fake:<id>`, for a mock server
    pub fn link_path(n: usize, id: &str) -> String {
        format!("/fake/{n}/{id}")
    }

    fn own(id: &RemoteId) -> ClientResult<&str> {
        match id.provider_id() {
            Some((FAKE, own)) => Ok(own),
            _ => Err(ClientError::ApiError(format!("{id} is not a fake id"))),
        }
    }
}

fn not_found() -> ClientError {
    // What the Put.io client says for a 404, which callers look for
    ClientError::ApiError("Resource not found.".to_string())
}

impl Provider for FakeProvider {
    fn name(&self) -> &'static str {
        FAKE
    }

    fn capabilities(&self) -> Capabilities {
        FAKE_CAPABILITIES
    }

    fn id_prefix(&self) -> Option<&'static str> {
        Some(FAKE)
    }

    fn account(&self) -> BoxFuture<'_, ClientResult<AccountInfo>> {
        Box::pin(async {
            Ok(AccountInfo {
                user_id: 1,
                username: "fake".to_string(),
                mail: "fake@example.invalid".to_string(),
                account_active: true,
                disk: DiskInfo {
                    size: 1 << 30,
                    used: 0,
                    avail: 1 << 30,
                },
                can_create_sub_account: false,
                avatar_url: None,
            })
        })
    }

    fn add_transfer<'a>(&'a self, _: NewTransfer<'a>) -> BoxFuture<'a, ClientResult<Transfer>> {
        Box::pin(async { Err(ClientError::ApiError("the fake adds no transfers".into())) })
    }

    fn list_transfers(&self) -> BoxFuture<'_, ClientResult<Vec<Transfer>>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn transfer(&self, _: RemoteId) -> BoxFuture<'_, ClientResult<Transfer>> {
        Box::pin(async { Err(not_found()) })
    }

    fn cancel_transfers(&self, _: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        Box::pin(async { Ok(()) })
    }

    /// One flat list: every file is at the root (the number 0), and nothing is inside
    /// a file
    fn list_files(&self, parent: RemoteId) -> BoxFuture<'_, ClientResult<FilesListResponse>> {
        Box::pin(async move {
            let files = if parent == 0 {
                self.files.lock().unwrap().clone()
            } else {
                Vec::new()
            };
            let mut root = entry(parent, "", 0);
            root.is_folder = true;
            root.file_type = "FOLDER".to_string();
            Ok(FilesListResponse {
                total: files.len() as i64,
                files,
                parent: root,
                cursor: None,
                partial: false,
            })
        })
    }

    fn file(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<FileEntry>> {
        Box::pin(async move {
            let files = self.files.lock().unwrap();
            files
                .iter()
                .find(|f| f.id == id)
                .cloned()
                .ok_or_else(not_found)
        })
    }

    /// A new address every time: only the newest link for a file is one a test serves
    fn download_link(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<String>> {
        Box::pin(async move {
            let own = Self::own(&id)?;
            let n = self.links_asked.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(format!("{}{}", self.base, Self::link_path(n, own)))
        })
    }

    fn download_request(&self, link: &str) -> ClientResult<reqwest::RequestBuilder> {
        Ok(self.http.get(link))
    }

    fn download_client(&self) -> &reqwest::Client {
        &self.http
    }

    fn delete_files(&self, ids: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        Box::pin(async move {
            self.files.lock().unwrap().retain(|f| !ids.contains(&f.id));
            self.deleted.lock().unwrap().extend(ids);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{provider_info, putio_for, require, Feature};

    #[test]
    fn the_fake_is_not_putio_and_no_config_can_name_it() {
        let fake = FakeProvider::new("http://fake.invalid");
        assert!(fake.as_putio().is_none());
        assert!(provider_info(FAKE).is_none());
        assert!(crate::connect(FAKE, crate::Credentials::Token("t".into())).is_err());
    }

    #[test]
    fn a_feature_the_fake_lacks_is_refused_and_one_it_has_is_not() {
        let fake = FakeProvider::new("http://fake.invalid");
        assert!(require(&fake, Feature::Search).is_ok());
        for feature in Feature::ALL {
            if feature == Feature::Search {
                continue;
            }
            let error = require(&fake, feature).expect_err("not available");
            assert!(error.is_not_available(), "{feature:?}");
            let message = error.to_string();
            assert!(message.contains(feature.label()), "{message}");
            assert!(message.contains("fake"), "{message}");
        }
        // It can search, but the search is written against Put.io: still not available
        assert!(putio_for(&fake, Feature::Search)
            .err()
            .expect("not Put.io")
            .is_not_available());
    }

    #[test]
    fn putio_has_every_feature() {
        let putio = crate::PutioApiClient::new("t".to_string());
        for feature in Feature::ALL {
            assert!(require(&putio, feature).is_ok(), "{feature:?}");
            assert!(putio_for(&putio, feature).is_ok(), "{feature:?}");
        }
        // The keys are the field names the API reports
        let json = serde_json::to_value(Capabilities::PUTIO).unwrap();
        for feature in Feature::ALL {
            assert_eq!(json[feature.key()], true, "{feature:?}");
        }
    }

    #[tokio::test]
    async fn ids_are_text_and_every_link_is_new() {
        let fake = FakeProvider::new("http://fake.invalid").with_file("ab12", "film.mkv", 3);
        let listed = fake.list_files(0.into()).await.unwrap();
        let id = listed.files[0].id.clone();
        assert_eq!(id.to_string(), "fake:ab12");
        assert_eq!(id.number(), None);
        assert_eq!(fake.file(id.clone()).await.unwrap().name, "film.mkv");
        let first = fake.download_link(id.clone()).await.unwrap();
        let second = fake.download_link(id.clone()).await.unwrap();
        assert_ne!(first, second);
        assert_eq!(fake.links_asked(), 2);
        fake.delete_files(vec![id.clone()]).await.unwrap();
        assert_eq!(fake.deleted(), std::slice::from_ref(&id));
        assert!(fake.file(id).await.unwrap_err().is_not_found());
    }
}
