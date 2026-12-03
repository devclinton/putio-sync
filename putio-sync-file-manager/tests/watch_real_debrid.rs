//! Watch folders on a provider that is not Put.io (feature 071, step 3), against a mock
//! Real-Debrid: a `.torrent` file is sent as its bytes and a `.magnet` file as its link,
//! and the folder set for the watch is not sent to a provider without folders. Nothing
//! here has run against a real account.

use std::path::PathBuf;
use std::time::Duration;

use mockito::{Matcher, ServerGuard};
use putio_sync_client::realdebrid::RealDebrid;
use putio_sync_db::models::Origin;
use putio_sync_db::Database;
use putio_sync_file_manager::{TorrentWatchCore, WatchStats};

const TORRENT: &[u8] = b"d8:announce0:e";
const MAGNET: &str = "magnet:?xt=urn:btih:c12fe1c06bba254a9dc9f519b335aa7c1367a88a";

struct Fixture {
    dir: tempfile::TempDir,
    watch: PathBuf,
    db: Database,
    server: ServerGuard,
}

async fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let watch = dir.path().join("watch");
    std::fs::create_dir(&watch).unwrap();
    let db = Database::new(dir.path().join(".putiosync.db"))
        .await
        .unwrap();
    let mut server = mockito::Server::new_async().await;
    // The check of earlier watch files reads the transfer list
    server
        .mock("GET", "/torrents")
        .match_query(Matcher::Any)
        .with_header("content-type", "application/json")
        .with_body("[]")
        .create_async()
        .await;
    Fixture {
        dir,
        watch,
        db,
        server,
    }
}

/// Real-Debrid knows torrent `id`, waiting for its files to be chosen
async fn known(server: &mut ServerGuard, id: &str) -> mockito::Mock {
    server
        .mock("GET", format!("/torrents/info/{id}").as_str())
        .with_header("content-type", "application/json")
        .with_body(format!(
            r#"{{"id":"{id}","filename":"film.mkv","hash":"c12fe1c06bba254a9dc9f519b335aa7c1367a88a","bytes":9,"host":"real-debrid.com","split":2000,"progress":0,"status":"waiting_files_selection","added":"2026-01-02T03:04:05.000Z","links":[],"files":[{{"id":1,"path":"/film.mkv","bytes":9,"selected":0}}]}}"#
        ))
        .create_async()
        .await;
    server
        .mock("POST", format!("/torrents/selectFiles/{id}").as_str())
        .with_status(204)
        .expect(1)
        .create_async()
        .await
}

/// One scan with a Put.io folder set for the watch, as a config written for Put.io has
async fn scan(f: &Fixture, delete: bool) -> WatchStats {
    let client = RealDebrid::with_base_url("test_token".to_string(), f.server.url())
        .with_busy_delay(Duration::from_millis(1));
    TorrentWatchCore::new()
        .scan_directories(
            std::slice::from_ref(&f.watch),
            &client,
            Some(9),
            None,
            delete,
            Some(&f.db),
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn a_torrent_file_is_sent_as_its_bytes() {
    let mut f = fixture().await;
    std::fs::write(f.watch.join("film.torrent"), TORRENT).unwrap();
    // Anything else, a Put.io upload or a folder lookup, has no mock and would fail
    let put = f
        .server
        .mock("PUT", "/torrents/addTorrent")
        .match_body(Matcher::Exact(String::from_utf8(TORRENT.to_vec()).unwrap()))
        .with_status(201)
        .with_body(r#"{"id":"NEW","uri":"u"}"#)
        .expect(1)
        .create_async()
        .await;
    let chosen = known(&mut f.server, "NEW").await;

    let stats = scan(&f, true).await;
    assert_eq!(stats.files_processed, 1, "{stats:?}");
    assert_eq!(stats.files_failed, 0);
    put.assert_async().await;
    chosen.assert_async().await;
    assert!(
        !f.watch.join("film.torrent").exists(),
        "deleted after the add"
    );

    // The transfer is known as one from this watch folder
    let origin =
        f.db.sources()
            .transfer_origin("rd:NEW".parse::<putio_sync_client::RemoteId>().unwrap())
            .await
            .unwrap()
            .expect("an origin");
    assert_eq!(origin.origin, Origin::Watch);
    assert_eq!(
        origin.watch_folder.as_deref(),
        Some(f.watch.to_str().unwrap())
    );
    drop(f.dir);
}

#[tokio::test]
async fn a_magnet_file_is_sent_as_its_link_and_is_not_sent_twice() {
    let mut f = fixture().await;
    std::fs::write(f.watch.join("film.magnet"), format!("{MAGNET}\n")).unwrap();
    let added = f
        .server
        .mock("POST", "/torrents/addMagnet")
        .match_body(Matcher::UrlEncoded("magnet".into(), MAGNET.into()))
        .with_status(201)
        .with_body(r#"{"id":"MAG","uri":"u"}"#)
        .expect(1)
        .create_async()
        .await;
    let chosen = known(&mut f.server, "MAG").await;

    // Kept in the watch folder: the second scan knows it and adds nothing
    let stats = scan(&f, false).await;
    assert_eq!(stats.files_processed, 1, "{stats:?}");
    let again = scan(&f, false).await;
    assert_eq!(again.files_processed, 0, "{again:?}");
    assert_eq!(again.files_failed, 0);
    added.assert_async().await;
    chosen.assert_async().await;
}
