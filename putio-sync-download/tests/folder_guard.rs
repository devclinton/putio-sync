//! The download folder guard (feature 073). A download folder on a share that is not
//! mounted is missing: it must not be created on the wrong disk, nothing may download
//! into it, and nothing may be deleted from Put.io while it is missing. Small payloads
//! against mockito; nothing reaches Put.io.

use std::path::PathBuf;
use std::sync::Arc;

use mockito::{Mock, ServerGuard};
use putio_sync_client::PutioApiClient;
use putio_sync_db::models::QueueStatus;
use putio_sync_db::Database;
use putio_sync_download::{DownloadConfig, DownloadManager};

const SIZE: usize = 2048;

struct Setup {
    server: ServerGuard,
    _tmp: tempfile::TempDir,
    /// The download folder: `<tmp>/share/downloads`, so its parent is missing too
    target: PathBuf,
    db: Arc<Database>,
    manager: DownloadManager,
}

async fn setup(delete_after_download: bool) -> Setup {
    let server = mockito::Server::new_async().await;
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("share").join("downloads");
    let db = Arc::new(
        Database::new(tmp.path().join(".putiosync.db"))
            .await
            .unwrap(),
    );
    let client = Arc::new(PutioApiClient::with_base_url("tok".into(), server.url()));
    let config = DownloadConfig {
        target_directory: target.clone(),
        delete_after_download,
        max_retries: 0,
        retry_initial_delay_secs: 0,
        ..DownloadConfig::default()
    };
    let manager = DownloadManager::new(client, db.clone(), config);
    Setup {
        server,
        _tmp: tmp,
        target,
        db,
        manager,
    }
}

impl Setup {
    async fn file(&mut self) -> Mock {
        self.server
            .mock("GET", "/files/1")
            .with_header("content-type", "application/json")
            .with_body(format!(
                r#"{{"file":{{"id":1,"name":"movie.mkv","size":{SIZE},"file_type":"VIDEO","parent_id":0,"is_folder":false,"is_shared":false,"crc32":null}},"status":"OK"}}"#
            ))
            .create_async()
            .await
    }

    async fn download(&mut self, times: usize) -> Mock {
        self.server
            .mock("GET", "/files/1/download")
            .with_body(vec![3u8; SIZE])
            .expect(times)
            .create_async()
            .await
    }

    async fn delete(&mut self, times: usize) -> Mock {
        self.server
            .mock("POST", "/files/delete")
            .with_header("content-type", "application/json")
            .with_body(r#"{"status":"OK"}"#)
            .expect(times)
            .create_async()
            .await
    }

    async fn queue(&self, relative_path: &str) {
        self.db
            .queue()
            .add_with_path_kept(
                1,
                "movie.mkv",
                SIZE as i64,
                "",
                relative_path,
                0,
                QueueStatus::Pending,
                false,
            )
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn a_missing_download_folder_is_not_created_and_nothing_is_deleted() {
    let mut s = setup(true).await;
    let _file = s.file().await;
    let download = s.download(0).await;
    let delete = s.delete(0).await;
    s.queue("").await;

    let _ = s.manager.process_queue().await;

    download.assert_async().await;
    delete.assert_async().await;
    assert!(!s.target.exists(), "the download folder was created");
    assert!(!s.target.parent().unwrap().exists());
    // The row waits for the folder: it is not dropped as done
    let row = s.db.queue().get_by_file_id(1).await.unwrap();
    assert!(row.is_some(), "the queue row was removed");
}

#[tokio::test]
async fn folders_inside_the_download_folder_are_still_created() {
    let mut s = setup(false).await;
    std::fs::create_dir_all(&s.target).unwrap();
    let _file = s.file().await;
    let download = s.download(1).await;
    s.queue("Movies/Film (2020)").await;

    assert!(s.manager.process_queue().await.unwrap());

    download.assert_async().await;
    let saved = s
        .target
        .join("Movies")
        .join("Film (2020)")
        .join("movie.mkv");
    assert_eq!(std::fs::read(saved).unwrap(), vec![3u8; SIZE]);
}

#[tokio::test]
async fn held_back_deletes_wait_while_the_download_folder_is_missing() {
    let mut s = setup(false).await;
    std::fs::create_dir_all(&s.target).unwrap();
    let _file = s.file().await;
    let _download = s.download(1).await;
    s.queue("").await;
    assert!(s.manager.process_queue().await.unwrap());
    assert!(s.db.downloads().find_by_file_id(1).await.unwrap().is_some());

    // The share goes away
    let away = s.target.with_file_name("unmounted");
    std::fs::rename(&s.target, &away).unwrap();
    let no_delete = s.delete(0).await;

    let done = s.manager.delete_remote(&[1.into()]).await;

    no_delete.assert_async().await;
    assert!(done.deleted.is_empty());
    // Not refused: the row stays and is tried again on the next tick
    assert!(done.refused.is_empty());

    // The share is back: the delete goes
    no_delete.remove_async().await;
    std::fs::rename(&away, &s.target).unwrap();
    let delete = s.delete(1).await;
    let done = s.manager.delete_remote(&[1.into()]).await;
    delete.assert_async().await;
    assert_eq!(done.deleted.len(), 1);
}
