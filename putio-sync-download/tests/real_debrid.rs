//! Real-Debrid through the download manager, against a mock server (feature 069,
//! T018): finished torrents are queued under text ids, each download asks for its link,
//! a link that ran out is asked for again, and the torrent is deleted with its last
//! file. Nothing here has run against a real account.

use std::sync::Arc;
use std::time::Duration;

use mockito::Matcher;
use putio_sync_client::realdebrid::RealDebrid;
use putio_sync_client::{Provider, RemoteId};
use putio_sync_db::models::{DownloadStatus, QueueStatus};
use putio_sync_db::Database;
use putio_sync_download::{DownloadConfig, DownloadManager};

const E1: &[u8] = b"episode one";
const E2: &[u8] = b"episode two, longer";
const FILM: &[u8] = b"the film";

fn id(text: &str) -> RemoteId {
    text.parse().unwrap()
}

fn torrent(id: &str, name: &str, links: usize, files: &str) -> String {
    let links: Vec<String> = (0..links)
        .map(|n| format!(r#""https://real-debrid.com/d/{id}{n}""#))
        .collect();
    format!(
        r#"{{"id":"{id}","filename":"{name}","hash":"h","bytes":1,"host":"real-debrid.com","split":2000,"progress":100,"status":"downloaded","added":"2026-01-02T03:04:05.000Z","links":[{}]{files}}}"#,
        links.join(",")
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

/// The answer to `unrestrict/link` for `link`: a download at `path` on the mock
async fn unrestrict(
    server: &mut mockito::ServerGuard,
    link: &str,
    name: &str,
    size: usize,
    path: &str,
) -> mockito::Mock {
    let download = format!("{}{path}", server.url());
    server
        .mock("POST", "/unrestrict/link")
        .match_body(Matcher::UrlEncoded("link".into(), link.into()))
        .with_body(format!(
            r#"{{"id":"X","filename":"{name}","filesize":{size},"link":"{link}","host":"real-debrid.com","chunks":16,"crc":1,"download":"{download}","streamable":1}}"#
        ))
        .create_async()
        .await
}

struct Setup {
    server: mockito::ServerGuard,
    dir: tempfile::TempDir,
    db: Arc<Database>,
    manager: DownloadManager,
}

/// An account with a two-episode pack (and a sample that was not chosen) and one film
async fn setup(max_retries: u32, delete_after_download: bool) -> Setup {
    let mut server = mockito::Server::new_async().await;
    get(
        &mut server,
        "/torrents",
        format!(
            "[{},{}]",
            torrent("PACK", "Show S01", 2, ""),
            torrent("ONE", "film.mkv", 1, "")
        ),
    )
    .await;
    let pack = format!(
        r#","files":[{{"id":1,"path":"/Season 1/e1.mkv","bytes":{},"selected":1}},{{"id":2,"path":"/sample.mkv","bytes":3,"selected":0}},{{"id":3,"path":"/Season 1/e2.mkv","bytes":{},"selected":1}}]"#,
        E1.len(),
        E2.len()
    );
    get(
        &mut server,
        "/torrents/info/PACK",
        torrent("PACK", "Show S01", 2, &pack),
    )
    .await;
    let one = format!(
        r#","files":[{{"id":1,"path":"/film.mkv","bytes":{},"selected":1}}]"#,
        FILM.len()
    );
    get(
        &mut server,
        "/torrents/info/ONE",
        torrent("ONE", "film.mkv", 1, &one),
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(
        Database::new(dir.path().join(".putiosync.db"))
            .await
            .unwrap(),
    );
    let provider = Arc::new(
        RealDebrid::with_base_url("test_token".to_string(), server.url())
            .with_busy_delay(Duration::from_millis(1)),
    );
    assert!(provider.as_putio().is_none());
    let config = DownloadConfig {
        target_directory: dir.path().to_path_buf(),
        max_retries,
        retry_initial_delay_secs: 0,
        delete_after_download,
        ..DownloadConfig::default()
    };
    let manager = DownloadManager::new(provider, db.clone(), config);
    Setup {
        server,
        dir,
        db,
        manager,
    }
}

#[tokio::test]
async fn finished_torrents_are_queued_downloaded_and_deleted() {
    let mut s = setup(0, true).await;

    let stats = s.manager.sync_downloads().await.unwrap();
    assert_eq!(stats.files_downloaded, 3, "two episodes and the film");
    for file in ["rd:PACK:1", "rd:PACK:3", "rd:ONE:1"] {
        let row = s.db.queue().get_by_file_id(id(file)).await.unwrap();
        let row = row.unwrap_or_else(|| panic!("{file} is queued under its text id"));
        assert_eq!(row.download_url, "", "a link that runs out is not kept");
    }
    assert!(
        s.db.queue()
            .get_by_file_id(id("rd:PACK:2"))
            .await
            .unwrap()
            .is_none(),
        "the file that was not chosen is not queued"
    );

    // The second chosen file (id 3) has the second link
    let asked = [
        unrestrict(
            &mut s.server,
            "https://real-debrid.com/d/PACK0",
            "e1.mkv",
            E1.len(),
            "/dl/e1",
        )
        .await,
        unrestrict(
            &mut s.server,
            "https://real-debrid.com/d/PACK1",
            "e2.mkv",
            E2.len(),
            "/dl/e2",
        )
        .await,
        unrestrict(
            &mut s.server,
            "https://real-debrid.com/d/ONE0",
            "film.mkv",
            FILM.len(),
            "/dl/film",
        )
        .await,
    ];
    let mut served = Vec::new();
    for (path, body) in [("/dl/e1", E1), ("/dl/e2", E2), ("/dl/film", FILM)] {
        let mock = s.server.mock("GET", path).with_body(body);
        // The API token is for the API: the download host is sent none
        let mock = mock.match_header("authorization", Matcher::Missing);
        served.push(mock.expect(1).create_async().await);
    }
    let pack_gone = s
        .server
        .mock("DELETE", "/torrents/delete/PACK")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    let one_gone = s
        .server
        .mock("DELETE", "/torrents/delete/ONE")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;

    while s.manager.process_queue().await.unwrap() {}

    for mock in asked.iter().chain(&served) {
        mock.assert_async().await;
    }
    let at = |path: &str| std::fs::read(s.dir.path().join(path)).unwrap();
    assert_eq!(at("Show S01/Season 1/e1.mkv"), E1);
    assert_eq!(at("Show S01/Season 1/e2.mkv"), E2);
    assert_eq!(at("film.mkv"), FILM);
    for file in ["rd:PACK:1", "rd:PACK:3", "rd:ONE:1"] {
        let row = s.db.downloads().find_by_file_id(id(file)).await.unwrap();
        let row = row.unwrap_or_else(|| panic!("{file} has a download row"));
        assert_eq!(row.status, DownloadStatus::Completed.to_string());
    }
    // One delete per torrent: the pack's only after its second file
    pack_gone.assert_async().await;
    one_gone.assert_async().await;
}

#[tokio::test]
async fn a_link_that_ran_out_is_asked_for_again_within_the_attempt() {
    // No retries: the new link is part of the one attempt
    let mut s = setup(0, false).await;
    s.manager.sync_downloads().await.unwrap();
    s.db.queue().remove(id("rd:PACK:1")).await.unwrap();
    s.db.queue().remove(id("rd:PACK:3")).await.unwrap();

    // Mocks are used in the order made: the first link is gone, the second works
    let gone = s
        .server
        .mock("GET", "/dl/old")
        .with_status(410)
        .expect(1)
        .create_async()
        .await;
    let first = unrestrict(
        &mut s.server,
        "https://real-debrid.com/d/ONE0",
        "film.mkv",
        FILM.len(),
        "/dl/old",
    )
    .await
    .expect(1);
    let second = unrestrict(
        &mut s.server,
        "https://real-debrid.com/d/ONE0",
        "film.mkv",
        FILM.len(),
        "/dl/new",
    )
    .await
    .expect(1);
    let served = s
        .server
        .mock("GET", "/dl/new")
        .with_body(FILM)
        .expect(1)
        .create_async()
        .await;

    while s.manager.process_queue().await.unwrap() {}

    for mock in [gone, first, second, served] {
        mock.assert_async().await;
    }
    assert_eq!(std::fs::read(s.dir.path().join("film.mkv")).unwrap(), FILM);
}

#[tokio::test]
async fn a_link_that_is_gone_twice_ends_the_attempt() {
    let mut s = setup(0, false).await;
    s.manager.sync_downloads().await.unwrap();
    s.db.queue().remove(id("rd:PACK:1")).await.unwrap();
    s.db.queue().remove(id("rd:PACK:3")).await.unwrap();
    let gone = s
        .server
        .mock("GET", "/dl/old")
        .with_status(404)
        .expect(2)
        .create_async()
        .await;
    let asked = unrestrict(
        &mut s.server,
        "https://real-debrid.com/d/ONE0",
        "film.mkv",
        FILM.len(),
        "/dl/old",
    )
    .await
    .expect(2);

    while s.manager.process_queue().await.unwrap() {}

    gone.assert_async().await;
    asked.assert_async().await;
    assert!(!s.dir.path().join("film.mkv").exists());
    let row = s.db.queue().get_by_file_id(id("rd:ONE:1")).await.unwrap();
    assert_eq!(row.unwrap().status, QueueStatus::Failed.to_string());
}

#[tokio::test]
async fn a_link_for_the_wrong_file_fails_the_download_and_is_not_tried_again() {
    // Three retries allowed: a refusal uses none of them
    let mut s = setup(3, false).await;
    s.manager.sync_downloads().await.unwrap();
    s.db.queue().remove(id("rd:PACK:1")).await.unwrap();
    s.db.queue().remove(id("rd:PACK:3")).await.unwrap();
    let asked = unrestrict(
        &mut s.server,
        "https://real-debrid.com/d/ONE0",
        "other.mkv",
        999,
        "/dl/other",
    )
    .await
    .expect(1);
    let never = s
        .server
        .mock("GET", "/dl/other")
        .expect(0)
        .create_async()
        .await;

    while s.manager.process_queue().await.unwrap() {}

    asked.assert_async().await;
    never.assert_async().await;
    let row = s.db.queue().get_by_file_id(id("rd:ONE:1")).await.unwrap();
    assert_eq!(row.unwrap().status, QueueStatus::Failed.to_string());
}
