//! The sync and download path runs on the provider interface alone (feature 069, step 1).
//! A provider that is not Put.io, with its files in memory, is synced, downloaded from and
//! deleted from. Nothing here is a Put.io call; the bytes come from a local mock server.

use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use mockito::Matcher;
use putio_sync_client::{
    AccountInfo, Capabilities, ClientError, ClientResult, FileEntry, FilesListResponse,
    NewTransfer, Provider, RemoteId, Transfer,
};
use putio_sync_db::models::DownloadStatus;
use putio_sync_db::Database;
use putio_sync_download::{dry_run, DownloadConfig, DownloadManager};

const SIZE: usize = 4096;
const SHOW: i64 = 10;
const EPISODE: i64 = 11;
const MOVIE: i64 = 12;

fn entry(id: i64, name: &str, parent: i64, folder: bool) -> FileEntry {
    FileEntry {
        id: id.into(),
        name: name.to_string(),
        size: if folder { 0 } else { SIZE as i64 },
        file_type: if folder { "FOLDER" } else { "VIDEO" }.to_string(),
        parent_id: Some(parent.into()),
        content_type: None,
        created_at: None,
        first_accessed_at: None,
        is_folder: folder,
        is_shared: false,
        screenshot: None,
        opensubtitles_hash: None,
        crc32: None,
        extension: None,
        sort_by: None,
    }
}

/// A cloud account that is not Put.io: a folder with one file, and one file beside it
struct Fake {
    files: Mutex<Vec<FileEntry>>,
    deleted: Mutex<Vec<i64>>,
    calls: Mutex<Vec<String>>,
    links: String,
    http: reqwest::Client,
}

impl Fake {
    fn new(links: String) -> Self {
        Self {
            files: Mutex::new(vec![
                entry(SHOW, "Show", 0, true),
                entry(EPISODE, "episode.mkv", SHOW, false),
                entry(MOVIE, "movie.mkv", 0, false),
            ]),
            deleted: Mutex::new(Vec::new()),
            calls: Mutex::new(Vec::new()),
            links,
            http: reqwest::Client::new(),
        }
    }

    fn called(&self, call: &str) {
        self.calls.lock().unwrap().push(call.to_string());
    }

    fn find(&self, id: RemoteId) -> ClientResult<FileEntry> {
        let files = self.files.lock().unwrap();
        files
            .iter()
            .find(|f| Some(f.id.clone()) == id.number().map(Into::into))
            .cloned()
            // What the Put.io client says for a 404, which callers look for
            .ok_or_else(|| ClientError::ApiError("Resource not found.".to_string()))
    }
}

impl Provider for Fake {
    fn name(&self) -> &'static str {
        "fake"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities::default()
    }

    fn account(&self) -> BoxFuture<'_, ClientResult<AccountInfo>> {
        Box::pin(async { Err(ClientError::ApiError("no account".to_string())) })
    }

    fn add_transfer<'a>(&'a self, _: NewTransfer<'a>) -> BoxFuture<'a, ClientResult<Transfer>> {
        Box::pin(async { Err(ClientError::ApiError("no transfers".to_string())) })
    }

    fn list_transfers(&self) -> BoxFuture<'_, ClientResult<Vec<Transfer>>> {
        self.called("list_transfers");
        Box::pin(async { Ok(Vec::new()) })
    }

    fn transfer(&self, _: RemoteId) -> BoxFuture<'_, ClientResult<Transfer>> {
        Box::pin(async { Err(ClientError::ApiError("Resource not found.".to_string())) })
    }

    fn cancel_transfers(&self, _: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        Box::pin(async { Ok(()) })
    }

    fn list_files(&self, parent: RemoteId) -> BoxFuture<'_, ClientResult<FilesListResponse>> {
        self.called("list_files");
        Box::pin(async move {
            let files: Vec<FileEntry> = self
                .files
                .lock()
                .unwrap()
                .iter()
                .filter(|f| f.parent_id == parent.number().map(Into::into))
                .cloned()
                .collect();
            Ok(FilesListResponse {
                total: files.len() as i64,
                files,
                parent: entry(parent.number().unwrap(), "", 0, true),
                cursor: None,
                partial: false,
            })
        })
    }

    fn file(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<FileEntry>> {
        self.called("file");
        Box::pin(async move { self.find(id) })
    }

    fn download_link(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<String>> {
        self.called("download_link");
        Box::pin(async move { Ok(format!("{}/served/{id}", self.links)) })
    }

    fn download_request(&self, link: &str) -> ClientResult<reqwest::RequestBuilder> {
        self.called("download_request");
        Ok(self.http.get(link).header("x-fake-key", "k"))
    }

    fn download_client(&self) -> &reqwest::Client {
        &self.http
    }

    fn delete_files(&self, ids: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        self.called("delete_files");
        Box::pin(async move {
            let ids: Vec<i64> = ids.iter().filter_map(RemoteId::number).collect();
            self.files
                .lock()
                .unwrap()
                .retain(|f| !ids.iter().any(|id| f.id == *id));
            self.deleted.lock().unwrap().extend(ids);
            Ok(())
        })
    }
}

#[tokio::test]
async fn a_provider_that_is_not_putio_is_synced_downloaded_and_deleted_from() {
    let mut server = mockito::Server::new_async().await;
    // The provider's own header is on the request, and no Put.io token
    let episode = server
        .mock("GET", format!("/served/{EPISODE}").as_str())
        .match_header("x-fake-key", "k")
        .match_header("authorization", Matcher::Missing)
        .with_body(vec![7u8; SIZE])
        .expect(1)
        .create_async()
        .await;
    let movie = server
        .mock("GET", format!("/served/{MOVIE}").as_str())
        .match_header("x-fake-key", "k")
        .with_body(vec![9u8; SIZE])
        .expect(1)
        .create_async()
        .await;

    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(
        Database::new(dir.path().join(".putiosync.db"))
            .await
            .unwrap(),
    );
    let fake = Arc::new(Fake::new(server.url()));
    assert!(fake.as_putio().is_none());
    let config = DownloadConfig {
        target_directory: dir.path().to_path_buf(),
        max_retries: 0,
        retry_initial_delay_secs: 0,
        delete_after_download: true,
        ..DownloadConfig::default()
    };

    // The walk a dry run makes sees both files
    let report = dry_run(fake.as_ref(), &config, std::time::Duration::from_secs(10))
        .await
        .unwrap();
    assert!(!report.partial);

    let manager = DownloadManager::new(fake.clone(), db.clone(), config);
    let stats = manager.sync_downloads().await.unwrap();
    assert_eq!(stats.files_downloaded, 2, "both files are queued");
    let queued = db.queue().get_all().await.unwrap();
    // This provider does not say its links last, so none is kept with a row; the
    // download asks for its own (step 2)
    assert!(queued.iter().all(|q| q.download_url.is_empty()));

    while manager.process_queue().await.unwrap() {}

    episode.assert_async().await;
    movie.assert_async().await;
    let saved = std::fs::read(dir.path().join("Show").join("episode.mkv")).unwrap();
    assert_eq!(saved, vec![7u8; SIZE]);
    let saved = std::fs::read(dir.path().join("movie.mkv")).unwrap();
    assert_eq!(saved, vec![9u8; SIZE]);
    for id in [EPISODE, MOVIE] {
        let row = db.downloads().find_by_file_id(id).await.unwrap().unwrap();
        assert_eq!(row.status, DownloadStatus::Completed.to_string());
    }

    let mut deleted = fake.deleted.lock().unwrap().clone();
    deleted.sort_unstable();
    assert_eq!(deleted, [EPISODE, MOVIE], "deleted through the provider");
    let calls = fake.calls.lock().unwrap().clone();
    for call in [
        "list_files",
        "file",
        "download_link",
        "download_request",
        "delete_files",
    ] {
        assert!(calls.iter().any(|c| c == call), "{call} was not called");
    }
}
