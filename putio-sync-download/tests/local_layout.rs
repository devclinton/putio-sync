//! The built-in local layout (`[download.layout]`): a download lands in tidy show and film
//! folders inside the download folder. The *arr's files keep their path, a plugin's
//! answer wins, and a retry lands on the same file.

use std::sync::Arc;
use std::time::Duration;

use putio_sync_client::{PutioApiClient, RetryPolicy};
use putio_sync_core::config::DownloadConfig as DownloadSettings;
use putio_sync_core::organise::LayoutConfig;
use putio_sync_core::sync_hooks::{FilterAnswer, Hook, HookFile, HookFuture, SyncHooks};
use putio_sync_db::Database;
use putio_sync_download::{DownloadConfig, DownloadFile, DownloadManager};

/// A plugin with a folder rule only
struct FolderPlugin;

impl SyncHooks for FolderPlugin {
    fn provides(&self, hook: Hook) -> bool {
        matches!(hook, Hook::Folder)
    }
    fn filter<'a>(&'a self, _: &'a HookFile) -> HookFuture<'a, Option<(FilterAnswer, String)>> {
        Box::pin(async { None })
    }
    fn folder<'a>(&'a self, _: &'a HookFile) -> HookFuture<'a, Option<String>> {
        Box::pin(async { Some("Plugin".to_string()) })
    }
    fn rename<'a>(&'a self, _: &'a HookFile) -> HookFuture<'a, Option<String>> {
        Box::pin(async { None })
    }
}

struct Setup {
    server: mockito::ServerGuard,
    dir: tempfile::TempDir,
    manager: DownloadManager,
}

async fn setup(layout: LayoutConfig) -> Setup {
    let server = mockito::Server::new_async().await;
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(
        Database::new(dir.path().join(".putiosync.db"))
            .await
            .unwrap(),
    );
    let client = Arc::new(
        PutioApiClient::with_base_url("test_token".to_string(), server.url()).with_retry_policy(
            RetryPolicy {
                max_attempts: 1,
                initial_delay: Duration::from_millis(1),
                max_delay: Duration::from_millis(1),
            },
        ),
    );
    let mut config = DownloadConfig::from(&DownloadSettings {
        target_directory: dir.path().to_path_buf(),
        layout,
        ..DownloadSettings::default()
    });
    config.max_retries = 0;
    config.retry_initial_delay_secs = 0;
    Setup {
        manager: DownloadManager::new(client, db, config),
        server,
        dir,
    }
}

fn both() -> LayoutConfig {
    LayoutConfig {
        tv: true,
        movies: true,
        ..LayoutConfig::default()
    }
}

async fn body(server: &mut mockito::ServerGuard, id: i64) -> mockito::Mock {
    server
        .mock("GET", format!("/files/{id}/download").as_str())
        .with_body("data")
        .create_async()
        .await
}

fn file(server: &mockito::ServerGuard, id: i64, name: &str, folder: &str) -> DownloadFile {
    DownloadFile {
        file_id: id.into(),
        filename: name.to_string(),
        relative_path: folder.to_string(),
        file_size: 4,
        download_url: format!("{}/files/{id}/download", server.url()),
        crc32: None,
        save_as: None,
        fixed_path: false,
        overwrite: true,
    }
}

const EPISODE: &str = "Some.Show.S01E02.1080p.WEB-DL.mkv";
const TIDY_EPISODE: &str = "TV Shows/Some Show/Season 01/Some Show - S01E02.mkv";

#[tokio::test]
async fn an_episode_and_a_film_land_in_tidy_folders() {
    let mut s = setup(both()).await;
    let _a = body(&mut s.server, 5).await;
    let _b = body(&mut s.server, 6).await;
    let _c = body(&mut s.server, 7).await;

    let done = s
        .manager
        .download_file(file(&s.server, 5, EPISODE, "Some.Show.S01E02"), None)
        .await
        .unwrap();
    assert!(done.success, "{:?}", done.error);
    assert_eq!(
        std::fs::read(s.dir.path().join(TIDY_EPISODE)).unwrap(),
        b"data"
    );
    assert!(!s.dir.path().join("Some.Show.S01E02").exists());

    let film = file(&s.server, 6, "A.Film.2019.1080p.BluRay.mkv", "A.Film.2019");
    assert!(s.manager.download_file(film, None).await.unwrap().success);
    assert!(s
        .dir
        .path()
        .join("Movies/A Film (2019)/A Film (2019).mkv")
        .is_file());

    // A name no kind reads stays where Put.io had it
    let other = file(&s.server, 7, "notes.txt", "Stuff");
    assert!(s.manager.download_file(other, None).await.unwrap().success);
    assert!(s.dir.path().join("Stuff/notes.txt").is_file());
}

#[tokio::test]
async fn the_layout_is_off_by_default() {
    let mut s = setup(LayoutConfig::default()).await;
    let _a = body(&mut s.server, 5).await;
    let done = s
        .manager
        .download_file(file(&s.server, 5, EPISODE, "Release"), None)
        .await
        .unwrap();
    assert!(done.success);
    assert!(s.dir.path().join("Release").join(EPISODE).is_file());
}

#[tokio::test]
async fn the_arrs_files_and_numbered_names_keep_theirs() {
    let mut s = setup(both()).await;
    let _a = body(&mut s.server, 5).await;
    let fixed = DownloadFile {
        fixed_path: true,
        ..file(&s.server, 5, EPISODE, "sonarr")
    };
    assert!(s.manager.download_file(fixed, None).await.unwrap().success);
    assert!(s.dir.path().join("sonarr").join(EPISODE).is_file());
    assert!(!s.dir.path().join("TV Shows").exists());

    // A numbered name from an earlier attempt is kept, in the tidy folder
    let numbered = DownloadFile {
        save_as: Some("Some Show - S01E02 (1).mkv".to_string()),
        ..file(&s.server, 5, EPISODE, "Release")
    };
    assert!(
        s.manager
            .download_file(numbered, None)
            .await
            .unwrap()
            .success
    );
    assert!(s
        .dir
        .path()
        .join("TV Shows/Some Show/Season 01/Some Show - S01E02 (1).mkv")
        .is_file());
}

#[tokio::test]
async fn a_plugins_folder_wins_and_the_layout_still_names_the_file() {
    let mut s = setup(both()).await;
    s.manager.set_sync_hooks(Arc::new(FolderPlugin));
    let _a = body(&mut s.server, 5).await;
    let done = s
        .manager
        .download_file(file(&s.server, 5, EPISODE, "Release"), None)
        .await
        .unwrap();
    assert!(done.success);
    assert!(s.dir.path().join("Plugin/Some Show - S01E02.mkv").is_file());
    assert!(!s.dir.path().join("TV Shows").exists());
}

#[tokio::test]
async fn a_second_attempt_lands_on_the_same_file() {
    let mut s = setup(both()).await;
    let _a = body(&mut s.server, 5).await;
    for _ in 0..2 {
        let done = s
            .manager
            .download_file(file(&s.server, 5, EPISODE, "Release"), None)
            .await
            .unwrap();
        assert!(done.success);
    }
    let season = s.dir.path().join("TV Shows/Some Show/Season 01");
    let names: Vec<_> = std::fs::read_dir(season)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    assert_eq!(names, vec!["Some Show - S01E02.mkv"]);
}

/// Another release of the same episode maps to the same tidy path. The first file's
/// Put.io copy may be gone already, so it is never resumed onto or replaced.
#[tokio::test]
async fn another_release_of_the_episode_is_saved_beside_the_first() {
    let mut s = setup(both()).await;
    let _a = body(&mut s.server, 5).await;
    let _b = s
        .server
        .mock("GET", "/files/6/download")
        .with_body("bigger-release")
        .create_async()
        .await;
    let first = DownloadFile {
        overwrite: false,
        ..file(&s.server, 5, EPISODE, "Release")
    };
    assert!(s.manager.download_file(first, None).await.unwrap().success);

    for on_existing in [
        putio_sync_core::config::ExistingFile::Resume,
        putio_sync_core::config::ExistingFile::Overwrite,
    ] {
        let mut config = s.manager.get_config().await;
        config.on_existing = on_existing;
        s.manager.update_config(config).await;
        let second = DownloadFile {
            file_size: 14,
            overwrite: false,
            ..file(&s.server, 6, "Some.Show.S01E02.2160p.WEB-DL.mkv", "Other")
        };
        let done = s.manager.download_file(second, None).await.unwrap();
        assert!(done.success, "{on_existing:?}: {:?}", done.error);
        assert_eq!(
            std::fs::read(s.dir.path().join(TIDY_EPISODE)).unwrap(),
            b"data",
            "{on_existing:?}: the first release is untouched"
        );
    }
    assert_eq!(
        std::fs::read(
            s.dir
                .path()
                .join("TV Shows/Some Show/Season 01/Some Show - S01E02 (1).mkv")
        )
        .unwrap(),
        b"bigger-release"
    );
}

/// A file the operator already had at the tidy path is not this download's either
#[tokio::test]
async fn a_file_already_in_the_library_is_kept() {
    let mut s = setup(both()).await;
    let _a = body(&mut s.server, 5).await;
    let season = s.dir.path().join("TV Shows/Some Show/Season 01");
    std::fs::create_dir_all(&season).unwrap();
    std::fs::write(season.join("Some Show - S01E02.mkv"), b"me").unwrap();
    let new = DownloadFile {
        overwrite: false,
        ..file(&s.server, 5, EPISODE, "Release")
    };
    let done = s.manager.download_file(new, None).await.unwrap();
    assert!(done.success, "{:?}", done.error);
    assert_eq!(
        std::fs::read(season.join("Some Show - S01E02.mkv")).unwrap(),
        b"me"
    );
    assert_eq!(
        std::fs::read(season.join("Some Show - S01E02 (1).mkv")).unwrap(),
        b"data"
    );
}
