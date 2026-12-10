//! When "delete from Put.io after download" may delete. A file is deleted from Put.io
//! only when the local copy is known to be the same file: downloaded and checked, or a
//! skipped local file whose CRC32 matched Put.io's. A same-size file with nothing to
//! compare stays on Put.io. Small payloads against mockito; nothing reaches Put.io.

use std::sync::Arc;

use mockito::{Mock, ServerGuard};
use putio_sync_client::PutioApiClient;
use putio_sync_core::config::ExistingFile;
use putio_sync_db::models::QueueStatus;
use putio_sync_db::Database;
use putio_sync_download::{DownloadConfig, DownloadManager};

const SIZE: usize = 4096;

fn crc(data: &[u8]) -> String {
    format!(
        "{:08x}",
        crc::Crc::<u32>::new(&crc::CRC_32_ISO_HDLC).checksum(data)
    )
}

struct Setup {
    server: ServerGuard,
    dir: tempfile::TempDir,
    db: Arc<Database>,
    manager: DownloadManager,
}

async fn setup() -> Setup {
    let server = mockito::Server::new_async().await;
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(
        Database::new(dir.path().join(".putiosync.db"))
            .await
            .unwrap(),
    );
    let client = Arc::new(PutioApiClient::with_base_url("tok".into(), server.url()));
    let config = DownloadConfig {
        target_directory: dir.path().to_path_buf(),
        on_existing: ExistingFile::Resume,
        delete_after_download: true,
        max_retries: 0,
        retry_initial_delay_secs: 0,
        ..DownloadConfig::default()
    };
    let manager = DownloadManager::new(client, db.clone(), config);
    Setup {
        server,
        dir,
        db,
        manager,
    }
}

impl Setup {
    /// Put.io's file 1, `movie.mkv`, with an optional CRC32
    async fn file(&mut self, crc32: Option<&str>) -> Mock {
        let crc32 = crc32.map_or("null".to_string(), |c| format!("\"{c}\""));
        self.server
            .mock("GET", "/files/1")
            .with_header("content-type", "application/json")
            .with_body(format!(
                r#"{{"file":{{"id":1,"name":"movie.mkv","size":{SIZE},"file_type":"VIDEO","parent_id":0,"is_folder":false,"is_shared":false,"crc32":{crc32}}},"status":"OK"}}"#
            ))
            .create_async()
            .await
    }

    /// Put.io's delete call, expected `times` times
    async fn delete(&mut self, times: usize) -> Mock {
        self.server
            .mock("POST", "/files/delete")
            .with_header("content-type", "application/json")
            .with_body(r#"{"status":"OK"}"#)
            .expect(times)
            .create_async()
            .await
    }

    /// No download request is expected: the local file is skipped
    async fn no_download(&mut self) -> Mock {
        self.server
            .mock("GET", "/files/1/download")
            .expect(0)
            .create_async()
            .await
    }

    fn local(&self, bytes: &[u8]) {
        std::fs::write(self.dir.path().join("movie.mkv"), bytes).unwrap();
    }

    async fn queue(&self) {
        self.db
            .queue()
            .add_with_path_kept(
                1,
                "movie.mkv",
                SIZE as i64,
                "",
                "",
                0,
                QueueStatus::Pending,
                false,
            )
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn same_size_file_without_a_putio_checksum_stays_on_putio() {
    let mut s = setup().await;
    let _file = s.file(None).await;
    let download = s.no_download().await;
    let delete = s.delete(0).await;
    // Another file that happens to have the same name and size
    s.local(&[7u8; SIZE]);
    s.queue().await;

    assert!(s.manager.process_queue().await.unwrap());

    download.assert_async().await;
    delete.assert_async().await;
    // The local file is left as it was
    let local = std::fs::read(s.dir.path().join("movie.mkv")).unwrap();
    assert_eq!(local, vec![7u8; SIZE]);
}

#[tokio::test]
async fn skipped_file_whose_checksum_matches_is_deleted_from_putio() {
    let mut s = setup().await;
    let _file = s.file(Some(&crc(&[5u8; SIZE]))).await;
    let download = s.no_download().await;
    let delete = s.delete(1).await;
    s.local(&[5u8; SIZE]);
    s.queue().await;

    assert!(s.manager.process_queue().await.unwrap());

    download.assert_async().await;
    delete.assert_async().await;
}

/// The database refuses to record finished downloads, as a full disk or a long
/// lock would
async fn refuse_download_rows(db: &Database) {
    sqlx::query(
        "CREATE TRIGGER refuse_downloads BEFORE INSERT ON downloads \
         BEGIN SELECT RAISE(ABORT, 'database is full'); END",
    )
    .execute(db.pool())
    .await
    .unwrap();
}

async fn accept_download_rows(db: &Database) {
    sqlx::query("DROP TRIGGER refuse_downloads")
        .execute(db.pool())
        .await
        .unwrap();
}

#[tokio::test]
async fn download_that_could_not_be_recorded_stays_on_putio_until_it_is() {
    let mut s = setup().await;
    let body = vec![9u8; SIZE];
    let _file = s.file(Some(&crc(&body))).await;
    let download = s
        .server
        .mock("GET", "/files/1/download")
        .with_body(body.clone())
        .expect(1)
        .create_async()
        .await;
    let no_delete = s.delete(0).await;
    refuse_download_rows(&s.db).await;
    s.queue().await;

    assert!(s.manager.process_queue().await.unwrap());

    download.assert_async().await;
    no_delete.assert_async().await;
    assert_eq!(std::fs::read(s.dir.path().join("movie.mkv")).unwrap(), body);
    assert!(s.db.downloads().find_by_file_id(1).await.unwrap().is_none());

    // With no completed row the next sync queues the file again; this time the
    // record is written and the matching local file lets the delete go ahead
    no_delete.remove_async().await;
    let delete = s.delete(1).await;
    accept_download_rows(&s.db).await;
    s.queue().await;

    assert!(s.manager.process_queue().await.unwrap());

    delete.assert_async().await;
    let row = s.db.downloads().find_by_file_id(1).await.unwrap().unwrap();
    assert_eq!(row.status, "completed");
}
