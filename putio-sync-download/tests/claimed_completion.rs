//! A finished download settles its queue row only under the claim it holds (plan 71):
//! a row cancelled and queued again, or claimed again by another worker, while the
//! download was finishing is that row's, and stays.
//!
//! A local HTTP server stands in for Put.io. It sends the start of the file, holds the
//! connection until the test has changed the row, then sends the rest: the download is
//! running when the row changes and succeeds afterwards.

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

const SIZE: usize = 64 * 1024;
const ID: i64 = 9;

/// `GET /files/9` returns the entry; `GET /files/9/download` sends 8 KiB, waits for the
/// returned `Notify`, then the rest. Also returns a flag set once a download was asked for.
async fn gated_server() -> (String, Arc<AtomicBool>, Arc<Notify>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(AtomicBool::new(false));
    let gate = Arc::new(Notify::new());
    let (flag, open) = (asked.clone(), gate.clone());
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            let (flag, open) = (flag.clone(), open.clone());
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
                    let _ = write.write_all(&[7u8; 8 * 1024]).await;
                    let _ = write.flush().await;
                    open.notified().await;
                    let _ = write.write_all(&vec![7u8; SIZE - 8 * 1024]).await;
                    let _ = write.flush().await;
                } else {
                    let _ = write
                        .write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n")
                        .await;
                }
                let _ = write.shutdown().await;
            });
        }
    });
    (url, asked, gate)
}

/// Run the queue, do `meanwhile` to the row once the download is on the wire, then let
/// the download finish. Returns the row's status afterwards (None: no row), and whether
/// the file was written.
async fn finish_while<F, Fut>(meanwhile: F) -> (Option<String>, bool)
where
    F: FnOnce(Arc<Database>) -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let (url, asked, gate) = gated_server().await;
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(
        Database::new(dir.path().join(".putiosync.db"))
            .await
            .unwrap(),
    );
    let client = Arc::new(PutioApiClient::with_base_url("tok".into(), url));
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
    meanwhile(db.clone()).await;
    gate.notify_one();
    run.await.unwrap().unwrap();
    let status = db
        .queue()
        .get_by_file_id(ID)
        .await
        .unwrap()
        .map(|row| row.status);
    (status, dir.path().join("file9.mkv").exists())
}

#[tokio::test]
async fn a_finished_download_takes_its_row_out_of_the_queue() {
    let (status, written) = finish_while(|_| async {}).await;
    assert!(written);
    assert_eq!(status, None);
}

/// Cancelled (the row removed) and queued again by a sync while the first download was
/// finishing: the new row waits for its own download
#[tokio::test]
async fn a_row_queued_again_after_a_cancel_is_not_taken_by_the_old_download() {
    let (status, written) = finish_while(|db| async move {
        db.queue().remove(ID).await.unwrap();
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
    })
    .await;
    assert!(written);
    assert_eq!(status.as_deref(), Some("pending"));
}

/// Put back to waiting and claimed by another worker: that worker's row stays
#[tokio::test]
async fn a_row_claimed_again_is_not_taken_by_the_old_download() {
    let (status, written) = finish_while(|db| async move {
        db.queue()
            .update_status(ID, QueueStatus::Pending)
            .await
            .unwrap();
        assert!(db.queue().claim_next_pending().await.unwrap().is_some());
    })
    .await;
    assert!(written);
    assert_eq!(status.as_deref(), Some("downloading"));
}

/// Paused in the last moments: the file is there, so the row goes, as before
#[tokio::test]
async fn a_row_paused_as_the_download_finishes_still_goes() {
    let (status, written) = finish_while(|db| async move {
        db.queue()
            .update_status(ID, QueueStatus::Paused)
            .await
            .unwrap();
    })
    .await;
    assert!(written);
    assert_eq!(status, None);
}
