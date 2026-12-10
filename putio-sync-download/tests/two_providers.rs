//! Put.io and Real-Debrid in one install (feature 071, step 4), each against its own
//! mock server: one sync fills one queue from both, each file is downloaded from the
//! provider that holds it and in that provider's way (Put.io's kept link with the
//! account's token, Real-Debrid's link asked for at the start and sent no token), and a
//! provider that is down does not stop the other. Nothing here has run against a real
//! Real-Debrid account.

use std::sync::Arc;
use std::time::Duration;

use mockito::{Matcher, ServerGuard};
use putio_sync_client::realdebrid::RealDebrid;
use putio_sync_client::{Provider, Providers, PutioApiClient, RemoteId, RetryPolicy};
use putio_sync_db::models::DownloadStatus;
use putio_sync_db::Database;
use putio_sync_download::{DownloadConfig, DownloadManager};

const ON_PUTIO: &[u8] = b"a file on put.io";
const ON_RD: &[u8] = b"a file on real-debrid!";

fn id(text: &str) -> RemoteId {
    text.parse().unwrap()
}

/// Put.io with one file, `60`, at its root
async fn putio(up: bool) -> ServerGuard {
    let mut server = mockito::Server::new_async().await;
    let root = r#"{"id":0,"name":"Root","size":0,"file_type":"FOLDER","parent_id":0,"is_folder":true,"is_shared":false}"#;
    let list = server.mock("GET", "/files/list?parent_id=0");
    let list = if up {
        list.with_header("content-type", "application/json")
            .with_body(format!(
                r#"{{"files":[{{"id":60,"name":"putio.mkv","size":{},"file_type":"VIDEO","parent_id":0,"is_folder":false,"is_shared":false}}],"parent":{root},"status":"OK"}}"#,
                ON_PUTIO.len()
            ))
    } else {
        list.with_status(503)
    };
    list.create_async().await;
    // Asked before a download starts: the file is still there
    server
        .mock("GET", "/files/60")
        .with_header("content-type", "application/json")
        .with_body(format!(
            r#"{{"file":{{"id":60,"name":"putio.mkv","size":{},"file_type":"VIDEO","parent_id":0,"is_folder":false,"is_shared":false}},"status":"OK"}}"#,
            ON_PUTIO.len()
        ))
        .create_async()
        .await;
    server
        .mock("GET", "/transfers/list")
        .with_header("content-type", "application/json")
        .with_body(r#"{"transfers":[],"status":"OK"}"#)
        .create_async()
        .await;
    server
}

/// Real-Debrid with one finished torrent, `ONE`, of one file
async fn real_debrid() -> ServerGuard {
    let mut server = mockito::Server::new_async().await;
    let torrent = |files: &str| {
        format!(
            r#"{{"id":"ONE","filename":"rd.mkv","hash":"h","bytes":1,"host":"real-debrid.com","split":2000,"progress":100,"status":"downloaded","added":"2026-01-02T03:04:05.000Z","links":["https://real-debrid.com/d/ONE0"]{files}}}"#
        )
    };
    for (path, body) in [
        ("/torrents", format!("[{}]", torrent(""))),
        (
            "/torrents/info/ONE",
            torrent(&format!(
                r#","files":[{{"id":1,"path":"/rd.mkv","bytes":{},"selected":1}}]"#,
                ON_RD.len()
            )),
        ),
    ] {
        server
            .mock("GET", path)
            .match_query(Matcher::Any)
            .with_header("content-type", "application/json")
            .with_body(body)
            .create_async()
            .await;
    }
    server
}

struct Setup {
    putio: ServerGuard,
    rd: ServerGuard,
    dir: tempfile::TempDir,
    db: Arc<Database>,
    manager: DownloadManager,
}

async fn setup(putio_up: bool) -> Setup {
    let putio = putio(putio_up).await;
    let rd = real_debrid().await;
    let default: Arc<dyn Provider> = Arc::new(
        PutioApiClient::with_base_url("putio-token".to_string(), putio.url()).with_retry_policy(
            RetryPolicy {
                max_attempts: 1,
                ..RetryPolicy::default()
            },
        ),
    );
    let other: Arc<dyn Provider> = Arc::new(
        RealDebrid::with_base_url("rd-token".to_string(), rd.url())
            .with_busy_delay(Duration::from_millis(1)),
    );
    let both = Arc::new(Providers::new(default, vec![other]).unwrap());
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(
        Database::new(dir.path().join(".putiosync.db"))
            .await
            .unwrap(),
    );
    let config = DownloadConfig {
        target_directory: dir.path().to_path_buf(),
        max_retries: 0,
        retry_initial_delay_secs: 0,
        ..DownloadConfig::default()
    };
    let manager = DownloadManager::new(both, db.clone(), config);
    Setup {
        putio,
        rd,
        dir,
        db,
        manager,
    }
}

/// Real-Debrid's answer for the torrent's link, and the file behind it
async fn serve_rd(rd: &mut ServerGuard) -> [mockito::Mock; 2] {
    let download = format!("{}/dl/rd", rd.url());
    let asked = rd
        .mock("POST", "/unrestrict/link")
        .match_body(Matcher::UrlEncoded(
            "link".into(),
            "https://real-debrid.com/d/ONE0".into(),
        ))
        .match_header("authorization", "Bearer rd-token")
        .with_body(format!(
            r#"{{"id":"X","filename":"rd.mkv","filesize":{},"link":"l","host":"real-debrid.com","chunks":16,"crc":1,"download":"{download}","streamable":1}}"#,
            ON_RD.len()
        ))
        .expect(1)
        .create_async()
        .await;
    // Neither provider's token goes to Real-Debrid's download host
    let served = rd
        .mock("GET", "/dl/rd")
        .match_header("authorization", Matcher::Missing)
        .with_body(ON_RD)
        .expect(1)
        .create_async()
        .await;
    [asked, served]
}

#[tokio::test]
async fn one_queue_is_filled_from_both_and_each_file_comes_from_its_own_provider() {
    let mut s = setup(true).await;

    let stats = s.manager.sync_downloads().await.unwrap();
    assert_eq!(stats.files_downloaded, 2, "one file from each provider");
    let queue = s.db.queue();
    let on_putio = queue.get_by_file_id(id("60")).await.unwrap().unwrap();
    assert!(
        on_putio.download_url.ends_with("/files/60/download"),
        "Put.io's link lasts and is kept: {}",
        on_putio.download_url
    );
    let on_rd = queue.get_by_file_id(id("rd:ONE:1")).await.unwrap().unwrap();
    assert_eq!(on_rd.download_url, "", "Real-Debrid's link is not kept");

    // Put.io's download carries Put.io's token, and only that one
    let from_putio = s
        .putio
        .mock("GET", "/files/60/download")
        .match_query(Matcher::Any)
        .match_header("authorization", "Bearer putio-token")
        .with_body(ON_PUTIO)
        .expect(1)
        .create_async()
        .await;
    let from_rd = serve_rd(&mut s.rd).await;

    while s.manager.process_queue().await.unwrap() {}

    from_putio.assert_async().await;
    for mock in &from_rd {
        mock.assert_async().await;
    }
    assert_eq!(
        std::fs::read(s.dir.path().join("putio.mkv")).unwrap(),
        ON_PUTIO
    );
    assert_eq!(std::fs::read(s.dir.path().join("rd.mkv")).unwrap(), ON_RD);
    for file in ["60", "rd:ONE:1"] {
        let row = s.db.downloads().find_by_file_id(id(file)).await.unwrap();
        let row = row.unwrap_or_else(|| panic!("{file} has a download row"));
        assert_eq!(row.status, DownloadStatus::Completed.to_string());
    }
}

#[tokio::test]
async fn a_provider_that_is_down_does_not_stop_the_other() {
    let mut s = setup(false).await;

    // Put.io's listing fails: the sync still queues what Real-Debrid holds
    let stats = s.manager.sync_downloads().await.unwrap();
    assert_eq!(stats.files_downloaded, 1, "{stats:?}");
    let from_rd = serve_rd(&mut s.rd).await;
    while s.manager.process_queue().await.unwrap() {}
    for mock in &from_rd {
        mock.assert_async().await;
    }
    assert_eq!(std::fs::read(s.dir.path().join("rd.mkv")).unwrap(), ON_RD);
    assert!(s
        .db
        .queue()
        .get_by_file_id(id("60"))
        .await
        .unwrap()
        .is_none());
}
