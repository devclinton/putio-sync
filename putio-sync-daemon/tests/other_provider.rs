//! The daemon on a provider that is not Put.io (feature 071, step 1): it is given the
//! provider, builds no Put.io client, and its download manager syncs and downloads from
//! it. Real-Debrid is a mock server here; nothing has run against a real account.

use std::sync::Arc;
use std::time::Duration;

use mockito::Matcher;
use putio_sync_client::realdebrid::RealDebrid;
use putio_sync_client::{Provider, PutioApiClient};
use putio_sync_daemon::daemon::check_stalls;
use putio_sync_daemon::{DaemonConfig, PutioDaemon};
use putio_sync_download::DownloadConfig;

const FILM: &[u8] = b"the film";

fn torrent(files: &str) -> String {
    format!(
        r#"{{"id":"ONE","filename":"film.mkv","hash":"h","bytes":8,"host":"real-debrid.com","split":2000,"progress":100,"status":"downloaded","added":"2026-01-02T03:04:05.000Z","links":["https://real-debrid.com/d/ONE0"]{files}}}"#
    )
}

async fn get(server: &mut mockito::ServerGuard, path: &str, body: String) {
    server
        .mock("GET", path)
        .match_query(Matcher::Any)
        .with_header("content-type", "application/json")
        .with_body(body)
        .create_async()
        .await;
}

#[tokio::test]
async fn the_daemon_downloads_from_a_provider_it_is_given() {
    let mut server = mockito::Server::new_async().await;
    get(&mut server, "/torrents", format!("[{}]", torrent(""))).await;
    get(
        &mut server,
        "/torrents/info/ONE",
        torrent(r#","files":[{"id":1,"path":"/film.mkv","bytes":8,"selected":1}]"#),
    )
    .await;
    let download = format!("{}/dl/film", server.url());
    server
        .mock("POST", "/unrestrict/link")
        .with_body(format!(
            r#"{{"id":"X","filename":"film.mkv","filesize":8,"link":"https://real-debrid.com/d/ONE0","host":"real-debrid.com","chunks":16,"crc":1,"download":"{download}","streamable":1}}"#
        ))
        .create_async()
        .await;
    let served = server
        .mock("GET", "/dl/film")
        .with_body(FILM)
        .expect(1)
        .create_async()
        .await;

    let dir = tempfile::tempdir().unwrap();
    let config = DaemonConfig {
        // A Put.io token that must go nowhere: no Put.io client is built
        oauth_token: "putio-token-not-to-be-used".to_string(),
        database_path: Some(dir.path().join(".putiosync.db")),
        download: DownloadConfig {
            target_directory: dir.path().to_path_buf(),
            retry_initial_delay_secs: 0,
            ..DownloadConfig::default()
        },
        ..DaemonConfig::default()
    };
    let provider: Arc<dyn Provider> = Arc::new(
        RealDebrid::with_base_url("rd-token".to_string(), server.url())
            .with_busy_delay(Duration::from_millis(1)),
    );
    let mut daemon = PutioDaemon::new(config).with_provider(provider);
    daemon.initialize().await.unwrap();

    assert_eq!(daemon.get_client().unwrap().name(), "real-debrid");
    assert!(
        daemon.get_putio().is_none(),
        "no Put.io client exists, so nothing can be sent to Put.io"
    );

    let manager = daemon.get_download_manager().expect("a local manager");
    let stats = manager.sync_downloads().await.unwrap();
    assert_eq!(stats.files_downloaded, 1);
    while manager.process_queue().await.unwrap() {}
    served.assert_async().await;
    assert_eq!(std::fs::read(dir.path().join("film.mkv")).unwrap(), FILM);

    // The stall check runs on the same provider
    let tracker = daemon.stall_tracker();
    let stalled = check_stalls(
        &*daemon.get_client().unwrap(),
        &tracker,
        std::time::SystemTime::now(),
    )
    .await
    .unwrap();
    assert_eq!(stalled, 0);
}

#[tokio::test]
async fn without_a_given_provider_the_daemon_is_on_putio_as_before() {
    let mut daemon = PutioDaemon::new(DaemonConfig {
        oauth_token: "t".to_string(),
        ..DaemonConfig::default()
    });
    daemon.initialize().await.unwrap();
    let client = daemon.get_client().unwrap();
    assert_eq!(client.name(), "putio");
    let putio: Arc<PutioApiClient> = daemon.get_putio().expect("the Put.io client");
    // The same client, not a second one: a new token reaches every job
    assert!(putio.set_token("new".to_string()));
    assert_eq!(
        client.as_putio().unwrap().get_auth_header().unwrap(),
        "Bearer new"
    );
}

#[tokio::test]
async fn a_new_token_reaches_real_debrid_without_a_restart() {
    let mut server = mockito::Server::new_async().await;
    let old = server
        .mock("GET", "/user")
        .match_header("authorization", "Bearer old")
        .with_status(401)
        .with_body(r#"{"error":"bad_token","error_code":8}"#)
        .create_async()
        .await;
    let new = server
        .mock("GET", "/user")
        .match_header("authorization", "Bearer new")
        .with_body(r#"{"id":1,"username":"u","email":"e","points":0,"locale":"en","avatar":"","type":"premium","premium":100,"expiration":"2027-01-01T00:00:00.000Z"}"#)
        .create_async()
        .await;
    let provider = RealDebrid::with_base_url("old".to_string(), server.url());
    assert!(provider.account().await.is_err());
    assert!(!provider.set_token("old".to_string()));
    assert!(provider.set_token(" new ".to_string()));
    provider.account().await.unwrap();
    old.assert_async().await;
    new.assert_async().await;
}
