//! `putio-sync status` and `putio-sync health` report on the config, the queue in the
//! database, the watch folders and the provider, and change nothing. `health` exits 1
//! when anything is wrong. Put.io is never asked here: the configs have no sign-in, or
//! name Real-Debrid, which is a mock server (`PUTIO_SYNC_REAL_DEBRID_URL`). Plan 67.

use assert_cmd::Command;
use mockito::{Matcher, Server, ServerGuard};
use predicates::prelude::*;
use putio_sync_db::models::QueueStatus;
use putio_sync_db::Database;
use std::path::{Path, PathBuf};

const TOKEN: &str = "SECRET-rd-status-token";

/// The file that marks a folder as the download folder (`putio-sync folder confirm`)
const MARKER: &str = ".putio-sync-folder";

/// A temporary folder with a confirmed `downloads` folder and, once written, a
/// `config.toml`
struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("downloads")).unwrap();
        std::fs::write(dir.path().join("downloads").join(MARKER), "").unwrap();
        Self { dir }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn config(&self) -> PathBuf {
        self.path().join("config.toml")
    }

    fn downloads(&self) -> PathBuf {
        self.path().join("downloads")
    }

    /// Write the config: the download folder, then `rest`
    fn write(&self, rest: &str) -> &Self {
        std::fs::write(
            self.config(),
            format!(
                "[download]\ntarget_directory = {:?}\nworkers = 3\n{rest}",
                self.downloads()
            ),
        )
        .unwrap();
        self
    }

    /// A config signed in to Real-Debrid
    fn real_debrid(&self) -> &Self {
        self.write(&format!(
            "\n[provider]\nname = \"real-debrid\"\n\n[auth]\nauth_method = \"Token\"\ntoken = \"{TOKEN}\"\n"
        ))
    }

    /// A queue with 2 waiting, 1 downloading, 1 paused and 1 failed
    async fn seed_queue(&self) {
        let db = Database::new(&self.path().join(".putiosync.db"))
            .await
            .unwrap();
        for (id, status) in [
            (1, QueueStatus::Pending),
            (2, QueueStatus::Pending),
            (3, QueueStatus::Downloading),
            (4, QueueStatus::Paused),
            (5, QueueStatus::Failed),
        ] {
            db.queue()
                .add(
                    id,
                    &format!("file-{id}.mkv"),
                    1024,
                    "http://unused.invalid/f",
                    "",
                    0,
                    QueueStatus::Pending,
                )
                .await
                .unwrap();
            db.queue().update_status(id, status).await.unwrap();
        }
        let _ = db.close().await;
    }

    fn cmd(&self, server: Option<&ServerGuard>) -> Command {
        let mut cmd = Command::cargo_bin("putio-sync").unwrap();
        // English, whatever the machine running the tests speaks
        for name in [
            "PUTIO_SYNC_LANG",
            "LANGUAGE",
            "LC_ALL",
            "LC_MESSAGES",
            "PUTIO_SYNC_CONFIG",
            "PUTIO_SYNC_PUTIO_TOKEN",
            "PUTIO_SYNC_API_TOKEN",
            "RUST_LOG",
            // A proxy would take the requests meant for the mock
            "HTTP_PROXY",
            "http_proxy",
            "HTTPS_PROXY",
            "https_proxy",
            "ALL_PROXY",
            "all_proxy",
        ] {
            cmd.env_remove(name);
        }
        cmd.env("LANG", "C").env("HOME", self.path());
        // Never the real service: an address nothing listens on unless a mock is given
        cmd.env(
            "PUTIO_SYNC_REAL_DEBRID_URL",
            server.map_or("http://127.0.0.1:9".to_string(), |s| s.url()),
        );
        cmd.arg("--config").arg(self.config());
        cmd
    }

    fn run(&self, args: &[&str]) -> assert_cmd::assert::Assert {
        self.cmd(None).args(args).assert()
    }

    /// Run against the mock, in a thread of its own: the mock lives on the test's runtime
    async fn run_with(&self, server: &ServerGuard, args: &[&str]) -> assert_cmd::assert::Assert {
        let mut cmd = self.cmd(Some(server));
        cmd.args(args);
        tokio::task::spawn_blocking(move || cmd.assert())
            .await
            .unwrap()
    }

    /// Everything in the folder but the command's own log (`~/.putiosync`) and SQLite's
    /// side files, sorted: what a command must leave as it found it
    fn files(&self) -> Vec<String> {
        fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                // SQLite's own side files appear when the database is read
                let name = path.display().to_string();
                if path == root.join(".putiosync")
                    || name.ends_with(".db-shm")
                    || name.ends_with(".db-wal")
                {
                    continue;
                }
                out.push(path.strip_prefix(root).unwrap().display().to_string());
                if path.is_dir() {
                    walk(&path, root, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(self.path(), self.path(), &mut out);
        out.sort();
        out
    }
}

fn json(assert: assert_cmd::assert::Assert) -> serde_json::Value {
    let out = assert.get_output().stdout.clone();
    serde_json::from_slice(&out).unwrap_or_else(|e| {
        panic!(
            "stdout is not JSON only ({e}):\n{}",
            String::from_utf8_lossy(&out)
        )
    })
}

async fn account(server: &mut ServerGuard, status: usize) -> mockito::Mock {
    server
        .mock("GET", "/user")
        .match_query(Matcher::Any)
        .match_header("authorization", format!("Bearer {TOKEN}").as_str())
        .with_status(status)
        .with_header("content-type", "application/json")
        .with_body(if status == 200 {
            r#"{"id": 42, "username": "someone", "email": "s@example.com", "type": "premium", "premium": 1000, "expiration": "2030-01-01T00:00:00.000Z", "points": 1, "locale": "en", "avatar": ""}"#
        } else {
            r#"{"error": "bad_token", "error_code": 8}"#
        })
        .expect_at_least(1)
        .create_async()
        .await
}

#[test]
fn with_no_config_status_says_so_and_health_fails() {
    let home = Home::new();
    home.run(&["status"])
        .success()
        .stdout(predicate::str::contains("No configuration file found"));
    home.run(&["health"])
        .code(1)
        .stdout(predicate::str::contains("No configuration file found"));
    let quick = json(home.run(&["status", "--json"]).success());
    assert_eq!(quick["download"]["workers_configured"], 0);
    assert!(quick["download_folder"].is_null());
    assert_eq!(
        home.files(),
        ["downloads", "downloads/.putio-sync-folder"],
        "status wrote something"
    );
}

#[test]
fn a_config_with_no_sign_in_is_a_warning_and_nothing_is_asked_or_written() {
    let home = Home::new();
    home.write("");
    let before = home.files();
    home.run(&["status"])
        .success()
        .stdout(predicate::str::contains("No authentication configured"))
        .stdout(predicate::str::contains("Download folder: available"));
    home.run(&["health"])
        .code(1)
        .stdout(predicate::str::contains("No authentication configured"));
    // No database is made by looking, and nothing is left in the download folder
    assert_eq!(home.files(), before);
}

#[tokio::test]
async fn status_counts_the_queue_in_the_database() {
    let home = Home::new();
    home.write("");
    home.seed_queue().await;
    let before = home.files();

    let quick = json(home.run(&["status", "--json"]).success());
    assert_eq!(quick["download"]["workers_configured"], 3);
    assert_eq!(quick["download"]["downloads_queued"], 2);
    assert_eq!(quick["download"]["downloads_active"], 1);
    assert_eq!(quick["download_folder"]["state"], "available");
    assert_eq!(
        quick["download_folder"]["path"],
        home.downloads().display().to_string()
    );
    home.run(&["status"])
        .success()
        .stdout(predicate::str::contains("1 active (3 workers), 2 queued"));

    let detailed = json(home.run(&["status", "--detailed", "--json"]).success());
    assert!(detailed.is_object());
    home.run(&["status", "--detailed"])
        .success()
        .stdout(predicate::str::is_empty().not());
    assert_eq!(home.files(), before);
}

#[test]
fn a_config_that_does_not_load_is_reported_by_status_and_fails_health() {
    let home = Home::new();
    std::fs::write(home.config(), "[download\nworkers = 3\n").unwrap();
    home.run(&["status"])
        .success()
        .stderr(predicate::str::contains("config.toml"))
        .stderr(predicate::str::contains("default settings"));
    // JSON stays JSON: the warning is on stderr
    let quick = json(home.run(&["status", "--json"]).success());
    assert_eq!(quick["status"], "summary");
    home.run(&["health"])
        .failure()
        .stdout(predicate::str::contains("System is healthy").not())
        .stderr(predicate::str::contains("config.toml"));
}

#[tokio::test]
async fn watch_folders_that_are_missing_are_counted() {
    let mut server = Server::new_async().await;
    account(&mut server, 200).await;
    let home = Home::new();
    let there = home.path().join("watch-a");
    std::fs::create_dir(&there).unwrap();
    let gone = home.path().join("watch-b");

    home.real_debrid();
    let base = std::fs::read_to_string(home.config()).unwrap();
    let with = |paths: &[&Path]| {
        let list: Vec<String> = paths.iter().map(|p| format!("{p:?}")).collect();
        std::fs::write(
            home.config(),
            format!("{base}\n[watch]\npaths = [{}]\n", list.join(", ")),
        )
        .unwrap();
    };

    with(&[&there]);
    home.run_with(&server, &["health"])
        .await
        .success()
        .stdout(predicate::str::contains("All watch directories accessible"));
    with(&[&there, &gone]);
    home.run_with(&server, &["health"])
        .await
        .code(1)
        .stdout(predicate::str::contains(
            "Some watch directories are not accessible",
        ));
    let quick = json(
        home.run_with(&server, &["status", "--json"])
            .await
            .success(),
    );
    assert_eq!(quick["watch"]["directories_count"], 2);
    assert_eq!(quick["watch"]["directories_accessible"], 1);
    with(&[&gone]);
    home.run_with(&server, &["health"])
        .await
        .code(1)
        .stdout(predicate::str::contains(
            "No watch directories are accessible",
        ));
}

#[tokio::test]
async fn a_signed_in_provider_that_answers_is_healthy() {
    let mut server = Server::new_async().await;
    let asked = account(&mut server, 200).await;
    let home = Home::new();
    home.real_debrid();

    home.run_with(&server, &["health"])
        .await
        .success()
        .stdout(predicate::str::contains("Configuration valid"))
        .stdout(predicate::str::contains("Download system ready"))
        .stdout(predicate::str::contains("System is healthy"))
        .stdout(predicate::str::contains(TOKEN).not())
        .stderr(predicate::str::contains(TOKEN).not());
    home.run_with(&server, &["status"])
        .await
        .success()
        .stdout(predicate::str::contains("Download system ready"))
        .stdout(predicate::str::contains(TOKEN).not());
    asked.assert_async().await;
}

#[tokio::test]
async fn a_provider_that_refuses_the_token_is_a_warning() {
    let mut server = Server::new_async().await;
    account(&mut server, 401).await;
    let home = Home::new();
    home.real_debrid();

    home.run_with(&server, &["health"])
        .await
        .code(1)
        .stdout(predicate::str::contains("Recent API errors detected"))
        .stdout(predicate::str::contains(TOKEN).not())
        .stderr(predicate::str::contains(TOKEN).not());
    home.run_with(&server, &["status"])
        .await
        .success()
        .stdout(predicate::str::contains("Recent API errors detected"));
    for args in [
        &["status", "--detailed"][..],
        &["status", "--detailed", "--json"],
    ] {
        home.run_with(&server, args)
            .await
            .success()
            .stdout(predicate::str::contains(TOKEN).not())
            .stderr(predicate::str::contains(TOKEN).not());
    }
}

#[tokio::test]
async fn a_provider_that_cannot_be_reached_is_a_warning_not_a_crash() {
    let home = Home::new();
    home.real_debrid();
    // Nothing listens on the address `cmd` gives without a mock
    home.run(&["health"])
        .code(1)
        .stdout(predicate::str::contains("Recent API errors detected"));
    home.run(&["status"]).success();
}

#[tokio::test]
async fn a_download_folder_that_is_missing_is_critical() {
    let mut server = Server::new_async().await;
    account(&mut server, 200).await;
    let home = Home::new();
    home.real_debrid();
    std::fs::remove_dir_all(home.downloads()).unwrap();
    let before = home.files();

    home.run_with(&server, &["health"])
        .await
        .code(1)
        .stdout(predicate::str::contains(
            "Download target directory does not exist",
        ));
    let quick = json(
        home.run_with(&server, &["status", "--json"])
            .await
            .success(),
    );
    assert_eq!(quick["download_folder"]["state"], "held");
    home.run_with(&server, &["status"])
        .await
        .success()
        .stdout(predicate::str::contains("Download folder: held"));
    assert_eq!(home.files(), before, "the missing folder was created");
}

/// A download folder that is there but not confirmed holds every download, so `health`
/// must not pass: this is what an unmounted share looks like
#[tokio::test]
async fn a_download_folder_that_is_held_fails_health_and_says_what_to_do() {
    let mut server = Server::new_async().await;
    account(&mut server, 200).await;
    let home = Home::new();
    home.real_debrid();
    std::fs::remove_file(home.downloads().join(MARKER)).unwrap();
    let before = home.files();

    home.run_with(&server, &["health"])
        .await
        .code(1)
        .stdout(predicate::str::contains("Download folder: held: marker"))
        .stdout(predicate::str::contains("putio-sync folder confirm"))
        .stdout(predicate::str::contains("System is healthy").not());
    let quick = json(
        home.run_with(&server, &["status", "--json"])
            .await
            .success(),
    );
    assert_eq!(quick["download_folder"]["state"], "held");
    assert_eq!(quick["download_folder"]["reason"], "marker");
    // Looking never confirms the folder, or writes to one that is held
    assert_eq!(home.files(), before);

    // With the marker not asked for, the same folder is fine
    let config = std::fs::read_to_string(home.config()).unwrap();
    std::fs::write(
        home.config(),
        config.replace("workers = 3", "workers = 3\nrequire_folder_marker = false"),
    )
    .unwrap();
    home.run_with(&server, &["health"])
        .await
        .success()
        .stdout(predicate::str::contains("Download folder: available"));
}
