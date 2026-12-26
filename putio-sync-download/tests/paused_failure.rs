//! A worker marks its file failed only while the queue row is still the one it claimed:
//! a file paused while its download was failing stays paused (plan 64).
//!
//! A local HTTP server stands in for Put.io. It sends the start of the file, holds the
//! connection until the test has changed the row, and then drops it: the download is
//! running when the row changes and fails afterwards, however busy the machine is.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use putio_sync_client::PutioApiClient;
use putio_sync_db::models::QueueStatus;
use putio_sync_db::Database;
use putio_sync_download::{DownloadConfig, DownloadManager};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::Notify;

const SIZE: usize = 512 * 1024;
const ID: i64 = 9;

/// `GET /files/9` returns the file entry. `GET /files/9/download` promises `SIZE` bytes,
/// sends one small chunk, waits for `cut` and closes. Returns the address, a flag set
/// once a download was asked for, and `cut`.
async fn cutting_server() -> (String, Arc<AtomicBool>, Arc<Notify>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(AtomicBool::new(false));
    let flag = asked.clone();
    let cut = Arc::new(Notify::new());
    let released = cut.clone();
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let flag = flag.clone();
            let released = released.clone();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut reader = BufReader::new(read);
                let mut line = String::new();
                if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                    return;
                }
                let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
                let path = path.split('?').next().unwrap_or("").to_string();
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).await.unwrap_or(0) == 0
                        || header.trim_end().is_empty()
                    {
                        break;
                    }
                }
                if path == format!("/files/{ID}") {
                    let body = format!(
                        r#"{{"file":{{"id":{ID},"name":"file{ID}.mkv","size":{SIZE},"file_type":"VIDEO","parent_id":0,"is_folder":false,"is_shared":false}},"status":"OK"}}"#
                    );
                    let head = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = write.write_all(head.as_bytes()).await;
                    let _ = write.write_all(body.as_bytes()).await;
                } else if path == format!("/files/{ID}/download") {
                    flag.store(true, Ordering::SeqCst);
                    let head = format!(
                        "HTTP/1.1 200 OK\r\ncontent-length: {SIZE}\r\nconnection: close\r\n\r\n"
                    );
                    if write.write_all(head.as_bytes()).await.is_err() {
                        return;
                    }
                    if write.write_all(&[7u8; 8 * 1024]).await.is_err() {
                        return;
                    }
                    let _ = write.flush().await;
                    // Dropped once the test says so, far short of the promised length
                    released.notified().await;
                    return;
                } else {
                    let _ = write
                        .write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n")
                        .await;
                }
                let _ = write.shutdown().await;
            });
        }
    });
    (url, asked, cut)
}

async fn setup(url: &str) -> (tempfile::TempDir, Arc<Database>, DownloadManager) {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(
        Database::new(dir.path().join(".putiosync.db"))
            .await
            .unwrap(),
    );
    let client = Arc::new(PutioApiClient::with_base_url("tok".into(), url.to_string()));
    let config = DownloadConfig {
        target_directory: dir.path().to_path_buf(),
        max_retries: 0,
        retry_initial_delay_secs: 0,
        workers: 1,
        ..DownloadConfig::default()
    };
    let manager = DownloadManager::new(client, db.clone(), config);
    db.queue()
        .add(
            ID,
            "file9.mkv",
            SIZE as i64,
            "",
            "",
            0,
            QueueStatus::Pending,
        )
        .await
        .unwrap();
    (dir, db, manager)
}

async fn status(db: &Database) -> Option<String> {
    db.queue()
        .get_by_file_id(ID)
        .await
        .unwrap()
        .map(|row| row.status)
}

/// Run the queue, and once the download is on the wire do `meanwhile` to the row; the
/// download then fails. No stop signal is sent: this is the stop that arrives too late,
/// or a change made by another process.
async fn fail_while<F, Fut>(meanwhile: F) -> Option<String>
where
    F: FnOnce(Arc<Database>) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let (url, asked, cut) = cutting_server().await;
    let (_dir, db, manager) = setup(&url).await;
    let worker = manager.clone();
    let run = tokio::spawn(async move { worker.process_queue().await });
    let start = Instant::now();
    while !asked.load(Ordering::SeqCst) {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "the download never started"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(status(&db).await.as_deref(), Some("downloading"));
    meanwhile(db.clone()).await;
    // `notify_one` keeps a permit, so the server sees it even if it is not waiting yet
    cut.notify_one();
    run.await.unwrap().unwrap();
    status(&db).await
}

#[tokio::test]
async fn a_download_that_fails_marks_its_row_failed() {
    let after = fail_while(|_| async {}).await;
    assert_eq!(after.as_deref(), Some("failed"));
}

#[tokio::test]
async fn a_file_paused_while_its_download_fails_stays_paused() {
    let after = fail_while(|db| async move {
        db.queue()
            .update_status(ID, QueueStatus::Paused)
            .await
            .unwrap();
    })
    .await;
    assert_eq!(
        after.as_deref(),
        Some("paused"),
        "the pause was overwritten"
    );
}

/// A row put back to waiting under the worker (as the Pause local downloads switch and a
/// re-download request do) is tried again, not marked failed
#[tokio::test]
async fn a_file_queued_again_while_its_download_fails_stays_queued() {
    let after = fail_while(|db| async move {
        db.queue()
            .update_status(ID, QueueStatus::Pending)
            .await
            .unwrap();
    })
    .await;
    assert_eq!(after.as_deref(), Some("pending"));
}

#[tokio::test]
async fn a_file_removed_while_its_download_fails_stays_removed() {
    let after = fail_while(|db| async move {
        db.queue().remove(ID).await.unwrap();
    })
    .await;
    assert_eq!(after, None);
}

/// A file cancelled through the API goes back to waiting while its first download is
/// still running, and a second worker claims it. When the first download then fails,
/// the row is the second worker's: it stays downloading (plan 69).
#[tokio::test]
async fn a_failure_does_not_settle_a_later_claim_of_the_same_file() {
    let after = fail_while(|db| async move {
        db.queue()
            .update_status(ID, QueueStatus::Pending)
            .await
            .unwrap();
        let second = db.queue().claim_next_pending().await.unwrap();
        assert!(second.is_some(), "the second worker found nothing to claim");
    })
    .await;
    assert_eq!(
        after.as_deref(),
        Some("downloading"),
        "the first worker's failure settled the second worker's claim"
    );
}
