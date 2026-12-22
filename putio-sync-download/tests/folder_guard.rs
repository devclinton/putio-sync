//! The download folder guard (feature 073). A download folder on a share that is not
//! mounted is missing: it must not be created on the wrong disk, nothing may download
//! into it, and nothing may be deleted from Put.io while it is missing. Small payloads
//! against mockito; nothing reaches Put.io.

use std::path::PathBuf;
use std::sync::Arc;

use mockito::{Mock, ServerGuard};
use putio_sync_client::PutioApiClient;
use putio_sync_core::download_folder::{FolderReason, MARKER_FILE};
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
    setup_with(delete_after_download, false).await
}

async fn setup_with(delete_after_download: bool, require_folder_marker: bool) -> Setup {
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
        require_folder_marker,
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

#[tokio::test]
async fn an_unmarked_folder_holds_downloads_until_it_is_confirmed() {
    let mut s = setup_with(true, true).await;
    std::fs::create_dir_all(&s.target).unwrap();
    let _file = s.file().await;
    let download = s.download(1).await;
    let delete = s.delete(1).await;
    s.queue("").await;

    // An empty folder with no marker and no earlier downloads: a stand-in, held
    assert!(!s.manager.process_queue().await.unwrap());
    assert_eq!(
        s.manager.download_folder().reason,
        Some(FolderReason::Marker)
    );
    assert!(s.db.downloads().find_by_file_id(1).await.unwrap().is_none());

    putio_sync_core::setup::write_folder_marker(&s.target).unwrap();
    assert_eq!(s.manager.check_download_folder().await, None);
    assert!(s.manager.process_queue().await.unwrap());
    download.assert_async().await;
    delete.assert_async().await;
}

#[tokio::test]
async fn turning_the_marker_rule_off_ends_the_hold_without_a_restart() {
    let mut s = setup_with(false, true).await;
    std::fs::create_dir_all(&s.target).unwrap();
    let _file = s.file().await;
    let download = s.download(1).await;
    s.queue("").await;
    assert!(!s.manager.process_queue().await.unwrap());

    let mut config = s.manager.get_config().await;
    config.require_folder_marker = false;
    s.manager.update_config(config).await;

    assert_eq!(s.manager.download_folder().reason, None);
    assert!(s.manager.process_queue().await.unwrap());
    download.assert_async().await;
    assert!(!s.target.join(MARKER_FILE).exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn downloads_go_on_by_themselves_once_the_folder_is_back() {
    let s = setup(false).await;
    assert_eq!(
        s.manager.check_download_folder().await,
        Some(FolderReason::Missing)
    );

    // The share is mounted: the background probe sees it within a few seconds
    std::fs::create_dir_all(&s.target).unwrap();
    let back = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while s.manager.download_folder().reason.is_some() {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await;
    assert!(back.is_ok(), "the hold did not end within 5 s");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg_attr(
    windows,
    ignore = "the test unmounts the share by renaming the folder, and Windows refuses to \
              rename a folder while a file in it is open"
)]
async fn a_folder_that_goes_away_mid_download_deletes_nothing_and_fails_nothing() {
    use std::time::Duration;

    let mut s = setup(true).await;
    std::fs::create_dir_all(&s.target).unwrap();
    let _file = s.file().await;
    // Half the file, a long pause, then the rest
    let _download = s
        .server
        .mock("GET", "/files/1/download")
        .with_chunked_body(|out| {
            out.write_all(&[3u8; SIZE / 2])?;
            out.flush()?;
            std::thread::sleep(Duration::from_secs(3));
            out.write_all(&[3u8; SIZE / 2])
        })
        .create_async()
        .await;
    let no_delete = s.delete(0).await;
    s.queue("").await;

    let manager = s.manager.clone();
    let run = tokio::spawn(async move { manager.process_queue().await });
    tokio::time::sleep(Duration::from_millis(300)).await;

    // The share goes away while the file streams
    let away = s.target.with_file_name("unmounted");
    std::fs::rename(&s.target, &away).unwrap();
    tokio::time::sleep(Duration::from_millis(4500)).await;
    no_delete.assert_async().await;

    // It comes back: whatever the download did, nothing was lost or marked failed
    no_delete.remove_async().await;
    let _delete = s.delete(1).await;
    std::fs::rename(&away, &s.target).unwrap();
    let _ = tokio::time::timeout(Duration::from_secs(10), run).await;

    let done = s.db.downloads().find_by_file_id(1).await.unwrap();
    match done {
        Some(d) if d.status == "completed" => {
            assert_eq!(std::fs::read(&d.local_path).unwrap(), vec![3u8; SIZE]);
        }
        _ => {
            let row = s.db.queue().get_by_file_id(1).await.unwrap();
            let row = row.expect("the queue row was dropped");
            assert_ne!(row.status, "failed", "{row:?}");
        }
    }
}
