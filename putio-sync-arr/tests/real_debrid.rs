//! Radarr/Sonarr items on a provider without folders (feature 071, step 2), against a
//! mock Real-Debrid: nothing is made at the provider for the category, and the category
//! decides the folder on disk. Nothing here has run against a real account.

use std::sync::Arc;
use std::time::Duration;

use mockito::{Matcher, Mock, ServerGuard};
use putio_sync_arr::{AddOutcome, AddSource, ArrService};
use putio_sync_client::realdebrid::RealDebrid;
use putio_sync_client::{Provider, RemoteId};
use putio_sync_core::config::ArrSettings;
use putio_sync_db::{ArrState, Database};
use putio_sync_download::{DownloadConfig, DownloadManager};

const HASH: &str = "c12fe1c06bba254a9dc9f519b335aa7c1367a88a";
const E1: &[u8] = b"episode one";
const E2: &[u8] = b"episode two, longer";
const FILM: &[u8] = b"the film";

fn id(text: &str) -> RemoteId {
    text.parse().unwrap()
}

fn magnet() -> String {
    format!("magnet:?xt=urn:btih:{}&dn=Show.S01", HASH.to_uppercase())
}

fn torrent(id: &str, name: &str, status: &str, links: usize, files: &str) -> String {
    let links: Vec<String> = (0..links)
        .map(|n| format!(r#""https://real-debrid.com/d/{id}{n}""#))
        .collect();
    let progress = if status == "downloaded" { 100 } else { 40 };
    format!(
        r#"{{"id":"{id}","filename":"{name}","hash":"{HASH}","bytes":30,"host":"real-debrid.com","split":2000,"progress":{progress},"status":"{status}","added":"2026-01-02T03:04:05.000Z","links":[{}]{files}}}"#,
        links.join(",")
    )
}

fn pack_files() -> String {
    format!(
        r#","files":[{{"id":1,"path":"/Season 1/e1.mkv","bytes":{},"selected":1}},{{"id":2,"path":"/Season 1/e2.mkv","bytes":{},"selected":1}}]"#,
        E1.len(),
        E2.len()
    )
}

fn film_files() -> String {
    format!(
        r#","files":[{{"id":1,"path":"/film.mkv","bytes":{},"selected":1}}]"#,
        FILM.len()
    )
}

struct Harness {
    server: ServerGuard,
    dir: tempfile::TempDir,
    db: Arc<Database>,
    downloads: Arc<DownloadManager>,
    service: ArrService,
}

impl Harness {
    async fn new() -> Self {
        Self::with(None).await
    }

    /// With `putio`, Real-Debrid is the second provider beside that Put.io, and the
    /// `sonarr` category is sent to Real-Debrid (feature 071, step 5)
    async fn with(putio: Option<Arc<dyn Provider>>) -> Self {
        let server = mockito::Server::new_async().await;
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(
            Database::new(dir.path().join(".putiosync.db"))
                .await
                .unwrap(),
        );
        let provider: Arc<dyn Provider> = Arc::new(
            RealDebrid::with_base_url("test_token".to_string(), server.url())
                .with_busy_delay(Duration::from_millis(1)),
        );
        let beside = putio.is_some();
        let provider: Arc<dyn Provider> = match putio {
            Some(putio) => {
                Arc::new(putio_sync_client::Providers::new(putio, vec![provider]).unwrap())
            }
            None => provider,
        };
        // The download folder must exist, with its marker: putio-sync never creates it (073)
        let target = dir.path().join("downloads");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join(".putio-sync-folder"), "").unwrap();
        let config = DownloadConfig {
            target_directory: target,
            retry_initial_delay_secs: 0,
            ..DownloadConfig::default()
        };
        let downloads = Arc::new(DownloadManager::new(provider.clone(), db.clone(), config));
        let settings = ArrSettings {
            enabled: true,
            username: "putio-sync".to_string(),
            password: Some("pw".to_string()),
            servers: vec![],
        };
        let service = ArrService::new(
            provider,
            db.clone(),
            downloads.clone(),
            settings,
            dir.path().join("downloads"),
        );
        let service = if beside {
            service
                .with_category_providers([("sonarr".to_string(), "real-debrid".to_string())].into())
        } else {
            service
        };
        Self {
            server,
            dir,
            db,
            downloads,
            service,
        }
    }

    fn target(&self) -> std::path::PathBuf {
        self.dir.path().join("downloads")
    }

    async fn get(&mut self, path: &str, body: String) -> Mock {
        self.server
            .mock("GET", path)
            .match_query(Matcher::Any)
            .with_header("content-type", "application/json")
            .with_body(body)
            .create_async()
            .await
    }

    /// The magnet is taken as torrent `id`, still downloading at Real-Debrid
    async fn add(&mut self, id: &str, name: &str, files: &str) {
        let taken = self
            .server
            .mock("POST", "/torrents/addMagnet")
            .match_body(Matcher::UrlEncoded("magnet".into(), magnet()))
            .with_status(201)
            .with_body(format!(r#"{{"id":"{id}","uri":"https://x/{id}"}}"#))
            .expect(1)
            .create_async()
            .await;
        let info = self
            .get(
                &format!("/torrents/info/{id}"),
                torrent(id, name, "downloading", 0, files),
            )
            .await;
        let dir = format!("{}/sonarr", self.target().display());
        let outcome = self
            .service
            .add(AddSource::Magnet(magnet()), Some(&dir))
            .await
            .unwrap();
        assert!(matches!(outcome, AddOutcome::Added(_)));
        taken.assert_async().await;
        info.remove_async().await;
    }

    /// Real-Debrid has finished torrent `id`
    async fn finished(&mut self, id: &str, name: &str, links: usize, files: &str) {
        self.get(
            "/torrents",
            format!("[{}]", torrent(id, name, "downloaded", links, "")),
        )
        .await;
        self.get(
            &format!("/torrents/info/{id}"),
            torrent(id, name, "downloaded", links, files),
        )
        .await;
    }

    /// `link` unrestricts to a download of `body`
    async fn serves(&mut self, link: &str, name: &str, path: &str, body: &[u8]) {
        let download = format!("{}{path}", self.server.url());
        self.server
            .mock("POST", "/unrestrict/link")
            .match_body(Matcher::UrlEncoded("link".into(), link.into()))
            .with_body(format!(
                r#"{{"id":"X","filename":"{name}","filesize":{},"link":"{link}","host":"real-debrid.com","chunks":16,"crc":1,"download":"{download}","streamable":1}}"#,
                body.len()
            ))
            .create_async()
            .await;
        self.server
            .mock("GET", path)
            .with_body(body)
            .create_async()
            .await;
    }

    async fn item(&self) -> putio_sync_db::ArrItem {
        self.db.arr().get_by_hash(HASH).await.unwrap().unwrap()
    }
}

#[tokio::test]
async fn a_pack_lands_under_its_category_with_nothing_made_at_the_provider() {
    let mut h = Harness::new().await;
    // Real-Debrid has no folders: any call that is not mocked here answers 501, and the
    // add below would fail on one
    h.add("PACK", "Show S01", &pack_files()).await;
    let item = h.item().await;
    assert_eq!(item.category, "sonarr");
    assert_eq!(item.transfer_id, Some(id("rd:PACK")));
    assert_eq!(item.state, ArrState::Putio);

    // Finished at Real-Debrid: the files are queued under the category's folder
    h.finished("PACK", "Show S01", 2, &pack_files()).await;
    h.service.refresh().await;
    let item = h.item().await;
    assert_eq!(item.state, ArrState::Local);
    assert_eq!(item.output_name.as_deref(), Some("Show S01"));
    for file in ["rd:PACK:1", "rd:PACK:2"] {
        let row = h.db.queue().get_by_file_id(id(file)).await.unwrap();
        assert_eq!(row.unwrap().relative_path, "sonarr/Show S01/Season 1");
    }

    // A restart in between changes nothing: the folder is with the queue rows
    h.serves("https://real-debrid.com/d/PACK0", "e1.mkv", "/dl/e1", E1)
        .await;
    h.serves("https://real-debrid.com/d/PACK1", "e2.mkv", "/dl/e2", E2)
        .await;
    while h.downloads.process_queue().await.unwrap() {}
    let season = h.target().join("sonarr/Show S01/Season 1");
    assert_eq!(std::fs::read(season.join("e1.mkv")).unwrap(), E1);
    assert_eq!(std::fs::read(season.join("e2.mkv")).unwrap(), E2);

    // Sonarr is told the same folder as with Put.io: <target>/<category>/<name>
    h.service.refresh().await;
    assert_eq!(h.item().await.state, ArrState::Done);
    let t = &h.service.torrents(None).await.unwrap()[0];
    assert_eq!(t["isFinished"], true);
    assert_eq!(t["name"], "Show S01");
    assert_eq!(t["downloadDir"], format!("{}/sonarr", h.target().display()));
}

#[tokio::test]
async fn a_one_file_torrent_lands_in_the_category_folder() {
    let mut h = Harness::new().await;
    h.add("ONE", "film.mkv", &film_files()).await;
    h.finished("ONE", "film.mkv", 1, &film_files()).await;
    h.service.refresh().await;
    let item = h.item().await;
    assert_eq!(item.state, ArrState::Local);
    assert_eq!(item.output_name.as_deref(), Some("film.mkv"));
    let row = h.db.queue().get_by_file_id(id("rd:ONE:1")).await.unwrap();
    assert_eq!(row.unwrap().relative_path, "sonarr");

    h.serves(
        "https://real-debrid.com/d/ONE0",
        "film.mkv",
        "/dl/film",
        FILM,
    )
    .await;
    while h.downloads.process_queue().await.unwrap() {}
    assert_eq!(
        std::fs::read(h.target().join("sonarr/film.mkv")).unwrap(),
        FILM
    );
}

#[tokio::test]
async fn the_folder_sync_leaves_the_item_to_the_arr_and_then_agrees_on_the_folder() {
    let mut h = Harness::new().await;
    h.add("PACK", "Show S01", &pack_files()).await;
    h.finished("PACK", "Show S01", 2, &pack_files()).await;

    // The sync runs before the *arr has seen the torrent finish: it takes nothing, or
    // the files would land outside the category
    let stats = h.downloads.sync_downloads().await.unwrap();
    assert_eq!(stats.files_downloaded, 0);
    assert!(h
        .db
        .queue()
        .get_by_file_id(id("rd:PACK:1"))
        .await
        .unwrap()
        .is_none());

    h.service.refresh().await;
    // A later sync sees the same files and leaves their folder alone
    h.downloads.sync_downloads().await.unwrap();
    let row = h.db.queue().get_by_file_id(id("rd:PACK:1")).await.unwrap();
    assert_eq!(row.unwrap().relative_path, "sonarr/Show S01/Season 1");
}

#[tokio::test]
async fn removing_a_finished_item_deletes_the_torrent_and_its_folder() {
    let mut h = Harness::new().await;
    h.add("PACK", "Show S01", &pack_files()).await;
    h.finished("PACK", "Show S01", 2, &pack_files()).await;
    h.service.refresh().await;
    h.serves("https://real-debrid.com/d/PACK0", "e1.mkv", "/dl/e1", E1)
        .await;
    h.serves("https://real-debrid.com/d/PACK1", "e2.mkv", "/dl/e2", E2)
        .await;
    while h.downloads.process_queue().await.unwrap() {}
    h.service.refresh().await;
    assert_eq!(h.item().await.state, ArrState::Done);

    let gone = h
        .server
        .mock("DELETE", "/torrents/delete/PACK")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    h.service.remove(HASH, true).await.unwrap();
    gone.assert_async().await;
    assert!(h.db.arr().get_by_hash(HASH).await.unwrap().is_none());
    assert!(!h.target().join("sonarr/Show S01").exists());
    assert!(h.target().join("sonarr").exists(), "the category stays");
}

#[tokio::test]
async fn a_category_can_be_sent_to_the_second_provider() {
    // Put.io is the default and answers only its transfer list: anything else asked of
    // it (a folder for the category, the add itself) would fail the add
    let mut putio = mockito::Server::new_async().await;
    let listed = putio
        .mock("GET", "/transfers/list")
        .with_header("content-type", "application/json")
        .with_body(r#"{"transfers":[],"status":"OK"}"#)
        .create_async()
        .await;
    let client: Arc<dyn Provider> = Arc::new(
        putio_sync_client::PutioApiClient::with_base_url("putio-token".to_string(), putio.url())
            .with_retry_policy(putio_sync_client::RetryPolicy {
                max_attempts: 1,
                ..Default::default()
            }),
    );
    let mut h = Harness::with(Some(client)).await;
    h.get("/torrents", "[]".to_string()).await;
    h.add("PACK", "Show S01", &pack_files()).await;
    let item = h.item().await;
    assert_eq!(item.category, "sonarr");
    assert_eq!(item.transfer_id, Some(id("rd:PACK")));
    drop(listed);
}
