//! A file whose id is text is queued, downloaded and deleted (feature 069, step 5).
//! The provider is the in-tree stand-in: text ids, no folders, links that run out.

use std::sync::Arc;

use putio_sync_client::testing::{fake_id, FakeProvider};
use putio_sync_client::Provider;
use putio_sync_db::models::DownloadStatus;
use putio_sync_db::Database;
use putio_sync_download::{DownloadConfig, DownloadManager};

const FILM: &[u8] = b"the film";
const SHOW: &[u8] = b"an episode";

#[tokio::test]
async fn text_ids_go_from_the_queue_to_a_finished_download() {
    let mut server = mockito::Server::new_async().await;
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(
        Database::new(dir.path().join(".putiosync.db"))
            .await
            .unwrap(),
    );
    let fake = Arc::new(
        FakeProvider::new(server.url())
            .with_file("AbC123", "film.mkv", FILM.len() as i64)
            .with_file("xyz-9", "episode.mkv", SHOW.len() as i64),
    );
    assert!(fake.as_putio().is_none());
    let config = DownloadConfig {
        target_directory: dir.path().to_path_buf(),
        max_retries: 2,
        retry_initial_delay_secs: 0,
        delete_after_download: true,
        ..DownloadConfig::default()
    };
    let manager = DownloadManager::new(fake.clone(), db.clone(), config);

    let stats = manager.sync_downloads().await.unwrap();
    assert_eq!(stats.files_downloaded, 2, "both files are queued");
    for id in ["AbC123", "xyz-9"] {
        let row = db.queue().get_by_file_id(fake_id(id)).await.unwrap();
        let row = row.unwrap_or_else(|| panic!("{id} is queued under its text id"));
        assert_eq!(row.file_id, fake_id(id));
        assert_eq!(row.download_url, "", "a link that runs out is not kept");
    }
    assert_eq!(fake.links_asked(), 0, "queueing asks for no link");

    // Whichever file goes first, its first link fails (a 503, which is tried again) and
    // its second works. The other file's link is then the third asked for.
    let mut served = Vec::new();
    for (id, body) in [("AbC123", FILM), ("xyz-9", SHOW)] {
        for n in 1..=3 {
            let mock = server.mock("GET", FakeProvider::link_path(n, id).as_str());
            let mock = if n == 1 {
                mock.with_status(503)
            } else {
                mock.with_body(body)
            };
            served.push(mock.create_async().await);
        }
    }

    while manager.process_queue().await.unwrap() {}

    assert_eq!(std::fs::read(dir.path().join("film.mkv")).unwrap(), FILM);
    assert_eq!(std::fs::read(dir.path().join("episode.mkv")).unwrap(), SHOW);
    assert_eq!(
        fake.links_asked(),
        3,
        "one link ran out and was asked again"
    );
    for id in ["AbC123", "xyz-9"] {
        let row = db.downloads().find_by_file_id(fake_id(id)).await.unwrap();
        let row = row.unwrap_or_else(|| panic!("{id} has a download row"));
        assert_eq!(row.status, DownloadStatus::Completed.to_string());
    }
    let mut deleted = fake.deleted();
    deleted.sort_by_key(ToString::to_string);
    assert_eq!(deleted, [fake_id("AbC123"), fake_id("xyz-9")]);
}
