//! A watch file that reuses the name of one uploaded earlier is a new request when its
//! content differs: it must be uploaded, not taken for the old file and deleted or
//! archived unsent. The same content under the same name is still uploaded once.

use putio_sync_client::PutioApiClient;
use putio_sync_db::Database;
use putio_sync_file_manager::{TorrentWatchCore, WatchStats};
use std::path::PathBuf;

const FIRST: &str = "magnet:?xt=urn:btih:aaa";
const SECOND: &str = "magnet:?xt=urn:btih:bbb";

struct Fixture {
    _dir: tempfile::TempDir,
    watch: PathBuf,
    archive: PathBuf,
    db: Database,
    server: mockito::ServerGuard,
}

impl Fixture {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let watch = dir.path().join("watch");
        std::fs::create_dir(&watch).unwrap();
        let db = Database::new(dir.path().join(".putiosync.db"))
            .await
            .unwrap();
        Self {
            archive: dir.path().join("archive"),
            _dir: dir,
            watch,
            db,
            server: mockito::Server::new_async().await,
        }
    }

    fn file(&self) -> PathBuf {
        self.watch.join("show.magnet")
    }

    /// Uploads of the magnet link containing `hash`, `times` in all
    async fn uploads(&mut self, hash: &str, times: usize) -> mockito::Mock {
        self.server
            .mock("POST", "/transfers/add")
            .match_body(mockito::Matcher::Regex(hash.to_string()))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                r#"{"transfer":{"id":77,"name":"x","status":"IN_QUEUE","created_at":"2026-01-01T00:00:00","save_parent_id":0},"status":"OK"}"#,
            )
            .expect(times)
            .create_async()
            .await
    }

    async fn scan(
        &self,
        core: &TorrentWatchCore,
        archive: Option<&PathBuf>,
        delete: bool,
    ) -> WatchStats {
        self.scan_with(core, archive, delete, Some(&self.db)).await
    }

    async fn scan_with(
        &self,
        core: &TorrentWatchCore,
        archive: Option<&PathBuf>,
        delete: bool,
        db: Option<&Database>,
    ) -> WatchStats {
        let client = PutioApiClient::with_base_url("test_token".to_string(), self.server.url());
        core.scan_directories(
            std::slice::from_ref(&self.watch),
            &client,
            None,
            archive,
            delete,
            db,
        )
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn a_new_file_with_a_deleted_files_name_is_uploaded() {
    let mut f = Fixture::new().await;
    let first = f.uploads("btih:aaa", 1).await;
    let second = f.uploads("btih:bbb", 1).await;
    let core = TorrentWatchCore::new();

    std::fs::write(f.file(), FIRST).unwrap();
    assert_eq!(f.scan(&core, None, true).await.files_processed, 1);
    assert!(!f.file().exists(), "the first file is deleted after upload");

    std::fs::write(f.file(), SECOND).unwrap();
    let stats = f.scan(&core, None, true).await;

    assert_eq!(stats.files_processed, 1, "the new file is uploaded");
    first.assert_async().await;
    second.assert_async().await;
}

#[tokio::test]
async fn a_new_file_with_an_archived_files_name_is_uploaded() {
    let mut f = Fixture::new().await;
    let first = f.uploads("btih:aaa", 1).await;
    let second = f.uploads("btih:bbb", 1).await;
    let core = TorrentWatchCore::new();
    let archive = f.archive.clone();

    std::fs::write(f.file(), FIRST).unwrap();
    assert_eq!(
        f.scan(&core, Some(&archive), false).await.files_processed,
        1
    );
    assert!(
        !f.file().exists(),
        "the first file is archived after upload"
    );

    std::fs::write(f.file(), SECOND).unwrap();
    let stats = f.scan(&core, Some(&archive), false).await;

    assert_eq!(stats.files_processed, 1, "the new file is uploaded");
    first.assert_async().await;
    second.assert_async().await;
}

#[tokio::test]
async fn a_kept_file_whose_content_is_replaced_is_uploaded() {
    let mut f = Fixture::new().await;
    let first = f.uploads("btih:aaa", 1).await;
    let second = f.uploads("btih:bbb", 1).await;
    let core = TorrentWatchCore::new();

    std::fs::write(f.file(), FIRST).unwrap();
    assert_eq!(f.scan(&core, None, false).await.files_processed, 1);
    assert!(f.file().exists(), "without an action the file stays");

    std::fs::write(f.file(), SECOND).unwrap();
    let stats = f.scan(&core, None, false).await;

    assert_eq!(stats.files_processed, 1, "the replaced file is uploaded");
    first.assert_async().await;
    second.assert_async().await;
}

#[tokio::test]
async fn the_same_content_under_the_same_name_is_uploaded_once() {
    let mut f = Fixture::new().await;
    let first = f.uploads("btih:aaa", 1).await;
    let core = TorrentWatchCore::new();

    std::fs::write(f.file(), FIRST).unwrap();
    assert_eq!(f.scan(&core, None, true).await.files_processed, 1);

    std::fs::write(f.file(), FIRST).unwrap();
    let stats = f.scan(&core, None, true).await;

    assert_eq!(stats.files_processed, 0, "the same link is not sent again");
    assert!(!f.file().exists(), "the repeat is cleaned up");
    first.assert_async().await;
}

#[tokio::test]
async fn after_a_restart_a_new_file_with_a_cleaned_up_files_name_is_uploaded() {
    let mut f = Fixture::new().await;
    let first = f.uploads("btih:aaa", 1).await;
    let second = f.uploads("btih:bbb", 1).await;

    std::fs::write(f.file(), FIRST).unwrap();
    let before = TorrentWatchCore::new();
    assert_eq!(f.scan(&before, None, true).await.files_processed, 1);

    // A new core, as after a restart: the database knows the first link, so the same
    // file dropped again is only cleaned up
    let core = TorrentWatchCore::new();
    std::fs::write(f.file(), FIRST).unwrap();
    let stats = f.scan(&core, None, true).await;
    assert_eq!((stats.files_processed, stats.cleaned_up), (0, 1));

    std::fs::write(f.file(), SECOND).unwrap();
    let stats = f.scan(&core, None, true).await;

    assert_eq!(stats.files_processed, 1, "the new file is uploaded");
    first.assert_async().await;
    second.assert_async().await;
}

#[tokio::test]
async fn without_a_database_a_new_file_with_a_deleted_files_name_is_uploaded() {
    let mut f = Fixture::new().await;
    let first = f.uploads("btih:aaa", 1).await;
    let second = f.uploads("btih:bbb", 1).await;
    let core = TorrentWatchCore::new();

    std::fs::write(f.file(), FIRST).unwrap();
    assert_eq!(
        f.scan_with(&core, None, true, None).await.files_processed,
        1
    );
    assert!(!f.file().exists(), "the first file is deleted after upload");

    std::fs::write(f.file(), SECOND).unwrap();
    let stats = f.scan_with(&core, None, true, None).await;

    assert_eq!(stats.files_processed, 1, "the new file is uploaded");
    first.assert_async().await;
    second.assert_async().await;
}

#[tokio::test]
async fn without_a_database_a_kept_file_is_uploaded_once() {
    let mut f = Fixture::new().await;
    let first = f.uploads("btih:aaa", 1).await;
    let core = TorrentWatchCore::new();

    std::fs::write(f.file(), FIRST).unwrap();
    assert_eq!(
        f.scan_with(&core, None, false, None).await.files_processed,
        1
    );
    let stats = f.scan_with(&core, None, false, None).await;

    assert_eq!(stats.files_processed, 0, "the kept file is not sent again");
    first.assert_async().await;
}
