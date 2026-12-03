//! Where a download's link comes from (feature 069, step 2). A link is asked for when
//! the download starts; the one stored with the queue row is never downloaded from. On
//! Put.io, whose links last, the row still holds the link and a retry uses the same one.
//! On a provider whose links expire, the row holds none and each retry asks again.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use putio_sync_client::{
    AccountInfo, Capabilities, ClientError, ClientResult, FileEntry, FilesListResponse,
    NewTransfer, Provider, PutioApiClient, RemoteId, RetryPolicy, Transfer,
};
use putio_sync_db::models::{DownloadStatus, QueueStatus};
use putio_sync_db::Database;
use putio_sync_download::{DownloadConfig, DownloadManager};

const FILE: i64 = 5;
const BODY: &[u8] = b"data";

fn file_json(id: i64, name: &str, parent: i64, folder: bool) -> String {
    format!(
        r#"{{"id":{id},"name":"{name}","size":{},"file_type":"{}","parent_id":{parent},"is_folder":{folder},"is_shared":false}}"#,
        if folder { 0 } else { BODY.len() },
        if folder { "FOLDER" } else { "VIDEO" }
    )
}

async fn json(server: &mut mockito::ServerGuard, path: &str, body: String) {
    server
        .mock("GET", path)
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(body)
        .create_async()
        .await;
}

struct Putio {
    server: mockito::ServerGuard,
    dir: tempfile::TempDir,
    db: Arc<Database>,
    manager: DownloadManager,
}

/// Put.io with one file, `film.mkv`, in the root
async fn putio(max_retries: u32) -> Putio {
    let mut server = mockito::Server::new_async().await;
    let film = file_json(FILE, "film.mkv", 0, false);
    let root = file_json(0, "Root", 0, true);
    json(
        &mut server,
        "/files/list?parent_id=0",
        format!(r#"{{"files":[{film}],"parent":{root},"status":"OK"}}"#),
    )
    .await;
    json(
        &mut server,
        "/files/5",
        format!(r#"{{"file":{film},"status":"OK"}}"#),
    )
    .await;
    json(
        &mut server,
        "/transfers/list",
        r#"{"transfers":[],"status":"OK"}"#.to_string(),
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(
        Database::new(dir.path().join(".putiosync.db"))
            .await
            .unwrap(),
    );
    let client = Arc::new(
        PutioApiClient::with_base_url("test_token".to_string(), server.url()).with_retry_policy(
            RetryPolicy {
                max_attempts: 1,
                initial_delay: Duration::from_millis(1),
                max_delay: Duration::from_millis(1),
            },
        ),
    );
    let config = DownloadConfig {
        target_directory: dir.path().to_path_buf(),
        max_retries,
        retry_initial_delay_secs: 0,
        ..DownloadConfig::default()
    };
    let manager = DownloadManager::new(client, db.clone(), config);
    Putio {
        server,
        dir,
        db,
        manager,
    }
}

#[tokio::test]
async fn a_sync_on_putio_still_stores_the_link_with_the_row() {
    let s = putio(0).await;
    let stats = s.manager.sync_downloads().await.unwrap();
    assert_eq!(stats.files_downloaded, 1);
    let row = s.db.queue().get_by_file_id(FILE).await.unwrap().unwrap();
    // What every earlier version wrote: an earlier binary reads the same row
    assert_eq!(
        row.download_url,
        format!("{}/files/5/download", s.server.url())
    );
}

#[tokio::test]
async fn a_row_queued_before_the_upgrade_downloads_from_a_new_link() {
    let mut s = putio(0).await;
    let served = s
        .server
        .mock("GET", "/files/5/download")
        .with_body(BODY)
        .expect(1)
        .create_async()
        .await;
    // A row as an earlier version left it, its link long dead
    s.db.queue()
        .add(
            FILE,
            "film.mkv",
            BODY.len() as i64,
            "http://127.0.0.1:1/gone",
            "",
            0,
            QueueStatus::Pending,
        )
        .await
        .unwrap();

    while s.manager.process_queue().await.unwrap() {}

    served.assert_async().await;
    assert_eq!(std::fs::read(s.dir.path().join("film.mkv")).unwrap(), BODY);
    let row = s.db.downloads().find_by_file_id(FILE).await.unwrap();
    assert_eq!(row.unwrap().status, DownloadStatus::Completed.to_string());
}

#[tokio::test]
async fn a_retry_on_putio_uses_the_same_link() {
    let mut s = putio(1).await;
    // Refused twice: the first try and the one retry ask the same address
    let refused = s
        .server
        .mock("GET", "/files/5/download")
        .with_status(503)
        .expect(2)
        .create_async()
        .await;
    s.db.queue()
        .add(
            FILE,
            "film.mkv",
            BODY.len() as i64,
            "",
            "",
            0,
            QueueStatus::Pending,
        )
        .await
        .unwrap();

    while s.manager.process_queue().await.unwrap() {}

    refused.assert_async().await;
    let row = s.db.queue().get_by_file_id(FILE).await.unwrap().unwrap();
    assert_eq!(row.status, QueueStatus::Failed.to_string());
}

/// A provider whose links run out: every link asked for is a new address, and only the
/// newest one is served
struct Expiring {
    base: String,
    asked: AtomicUsize,
    http: reqwest::Client,
}

fn expiring_file() -> FileEntry {
    FileEntry {
        id: FILE.into(),
        name: "film.mkv".to_string(),
        size: BODY.len() as i64,
        file_type: "VIDEO".to_string(),
        parent_id: Some(0.into()),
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

impl Provider for Expiring {
    fn name(&self) -> &'static str {
        "expiring"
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
        Box::pin(async { Ok(Vec::new()) })
    }

    fn transfer(&self, _: RemoteId) -> BoxFuture<'_, ClientResult<Transfer>> {
        Box::pin(async { Err(ClientError::ApiError("Resource not found.".to_string())) })
    }

    fn cancel_transfers(&self, _: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        Box::pin(async { Ok(()) })
    }

    fn list_files(&self, parent: RemoteId) -> BoxFuture<'_, ClientResult<FilesListResponse>> {
        Box::pin(async move {
            let mut root = expiring_file();
            (root.id, root.is_folder) = (0.into(), true);
            let files = if parent.number() == Some(0) {
                vec![expiring_file()]
            } else {
                Vec::new()
            };
            Ok(FilesListResponse {
                total: files.len() as i64,
                files,
                parent: root,
                cursor: None,
                partial: false,
            })
        })
    }

    fn file(&self, _: RemoteId) -> BoxFuture<'_, ClientResult<FileEntry>> {
        Box::pin(async { Ok(expiring_file()) })
    }

    fn download_link(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<String>> {
        let n = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
        Box::pin(async move { Ok(format!("{}/link/{n}/{id}", self.base)) })
    }

    fn download_request(&self, link: &str) -> ClientResult<reqwest::RequestBuilder> {
        Ok(self.http.get(link))
    }

    fn download_client(&self) -> &reqwest::Client {
        &self.http
    }

    fn delete_files(&self, _: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn links_that_expire_are_not_stored_and_a_retry_asks_for_a_new_one() {
    let mut server = mockito::Server::new_async().await;
    let first = server
        .mock("GET", "/link/1/5")
        .with_status(503)
        .expect(1)
        .create_async()
        .await;
    let second = server
        .mock("GET", "/link/2/5")
        .with_body(BODY)
        .expect(1)
        .create_async()
        .await;
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(
        Database::new(dir.path().join(".putiosync.db"))
            .await
            .unwrap(),
    );
    let provider = Arc::new(Expiring {
        base: server.url(),
        asked: AtomicUsize::new(0),
        http: reqwest::Client::new(),
    });
    let config = DownloadConfig {
        target_directory: dir.path().to_path_buf(),
        max_retries: 1,
        retry_initial_delay_secs: 0,
        ..DownloadConfig::default()
    };
    let manager = DownloadManager::new(provider.clone(), db.clone(), config);

    let stats = manager.sync_downloads().await.unwrap();
    assert_eq!(stats.files_downloaded, 1);
    let row = db.queue().get_by_file_id(FILE).await.unwrap().unwrap();
    assert_eq!(row.download_url, "", "no link is kept with the row");
    assert_eq!(
        provider.asked.load(Ordering::SeqCst),
        0,
        "queueing asks for no link"
    );

    while manager.process_queue().await.unwrap() {}

    first.assert_async().await;
    second.assert_async().await;
    assert_eq!(provider.asked.load(Ordering::SeqCst), 2);
    assert_eq!(std::fs::read(dir.path().join("film.mkv")).unwrap(), BODY);
}

/// Put.io's links last (069, T018): a 410 from its download host is a failure like any
/// other 4xx, and no second link is asked for. Only a provider whose links run out
/// gets a new one (`real_debrid.rs`).
#[tokio::test]
async fn a_gone_link_on_putio_is_not_asked_for_again() {
    for status in [410, 404] {
        let mut s = putio(0).await;
        let gone = s
            .server
            .mock("GET", "/files/5/download")
            .with_status(status)
            .expect(1)
            .create_async()
            .await;
        s.db.queue()
            .add(
                FILE,
                "film.mkv",
                BODY.len() as i64,
                "",
                "",
                0,
                QueueStatus::Pending,
            )
            .await
            .unwrap();

        while s.manager.process_queue().await.unwrap() {}

        gone.assert_async().await;
        let row = s.db.queue().get_by_file_id(FILE).await.unwrap().unwrap();
        assert_eq!(row.status, QueueStatus::Failed.to_string(), "{status}");
    }
}
