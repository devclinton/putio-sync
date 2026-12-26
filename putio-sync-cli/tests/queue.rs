//! `putio-sync queue pause|resume|retry|remove|priority` act only on rows that are in the
//! queue and in a status the action applies to, say so for the rest, and fail when any id
//! was refused (plan 61)

use assert_cmd::Command;
use assert_fs::prelude::*;
use predicates::prelude::*;
use putio_sync_db::models::QueueStatus;
use putio_sync_db::Database;

/// A config in a temporary folder with its database beside it, holding one row per
/// status: 1 pending, 2 downloading, 3 paused, 4 failed, 5 completed
struct Queue {
    dir: assert_fs::TempDir,
}

impl Queue {
    async fn seeded() -> Self {
        let dir = assert_fs::TempDir::new().unwrap();
        let downloads = dir.child("downloads");
        downloads.create_dir_all().unwrap();
        dir.child("config.toml")
            .write_str(&format!(
                "[download]\ntarget_directory = {:?}\n",
                downloads.path()
            ))
            .unwrap();
        let queue = Self { dir };
        let db = queue.db().await;
        for (id, status) in [
            (1, QueueStatus::Pending),
            (2, QueueStatus::Downloading),
            (3, QueueStatus::Paused),
            (4, QueueStatus::Failed),
            (5, QueueStatus::Completed),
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
        queue
    }

    async fn db(&self) -> Database {
        Database::new(&self.dir.path().join(".putiosync.db"))
            .await
            .unwrap()
    }

    /// `(file id, status, priority)` of every row, by file id
    async fn rows(&self) -> Vec<(String, String, i64)> {
        let mut rows: Vec<_> = self
            .db()
            .await
            .queue()
            .get_all()
            .await
            .unwrap()
            .into_iter()
            .map(|item| (item.file_id.to_string(), item.status, item.priority))
            .collect();
        rows.sort();
        rows
    }

    async fn status(&self, id: &str) -> Option<String> {
        self.rows()
            .await
            .into_iter()
            .find(|row| row.0 == id)
            .map(|row| row.1)
    }

    fn run(&self, args: &[&str]) -> assert_cmd::assert::Assert {
        let mut cmd = Command::cargo_bin("putio-sync").unwrap();
        // English, whatever the machine running the tests speaks
        for name in ["PUTIO_SYNC_LANG", "LANGUAGE", "LC_ALL", "LC_MESSAGES"] {
            cmd.env_remove(name);
        }
        cmd.env("LANG", "C")
            .env("HOME", self.dir.path())
            .env_remove("PUTIO_SYNC_CONFIG")
            .env_remove("RUST_LOG")
            .arg("--config")
            .arg(self.dir.path().join("config.toml"))
            .arg("queue")
            .args(args);
        cmd.assert()
    }
}

#[tokio::test]
async fn an_id_that_is_not_in_the_queue_is_an_error_for_every_action() {
    let queue = Queue::seeded().await;
    let before = queue.rows().await;
    for args in [
        &["pause", "99"][..],
        &["resume", "99"],
        &["retry", "99"],
        &["remove", "99"],
        &["priority", "99", "7"],
    ] {
        queue
            .run(args)
            .failure()
            .stdout(predicate::str::contains("99").not())
            .stderr(predicate::str::contains("99"))
            .stderr(predicate::str::contains("not in the queue"));
        assert_eq!(queue.rows().await, before, "{args:?} changed the queue");
    }
}

#[tokio::test]
async fn pause_takes_waiting_rows_only() {
    let queue = Queue::seeded().await;
    queue
        .run(&["pause", "1"])
        .success()
        .stdout(predicate::str::contains("Paused 1 queue item(s)"));
    assert_eq!(queue.status("1").await.as_deref(), Some("paused"));

    for (id, status) in [("3", "paused"), ("4", "failed"), ("5", "completed")] {
        queue
            .run(&["pause", id])
            .failure()
            .stderr(predicate::str::contains(status));
        assert_eq!(queue.status(id).await.as_deref(), Some(status));
    }
}

/// The daemon's running download cannot be stopped from this process, so its row is not
/// marked paused while it carries on
#[tokio::test]
async fn pause_leaves_a_running_download_alone_and_says_how_to_stop_it() {
    let queue = Queue::seeded().await;
    queue
        .run(&["pause", "2"])
        .failure()
        .stdout(predicate::str::contains("Paused 0 queue item(s)"))
        .stderr(predicate::str::contains("it is downloading"))
        .stderr(predicate::str::contains("web UI"));
    assert_eq!(queue.status("2").await.as_deref(), Some("downloading"));
}

#[tokio::test]
async fn a_text_id_and_a_repeated_id_are_handled() {
    let queue = Queue::seeded().await;
    let id: putio_sync_client::RemoteId = "rd:ABC123".parse().unwrap();
    queue
        .db()
        .await
        .queue()
        .add(id, "rd.mkv", 1, "", "", 0, QueueStatus::Pending)
        .await
        .unwrap();
    queue
        .run(&["pause", "rd:ABC123", "rd:ABC123"])
        .success()
        .stdout(predicate::str::contains("Paused 1 queue item(s)"));
    assert_eq!(queue.status("rd:ABC123").await.as_deref(), Some("paused"));

    // An id named twice is refused once
    let output = queue.run(&["retry", "5", "5", "rd:NOPE"]).failure();
    let stderr = String::from_utf8_lossy(&output.get_output().stderr).into_owned();
    assert_eq!(stderr.matches("left alone:").count(), 2, "{stderr}");
    assert!(
        stderr.contains("2 of 2 file(s) were left alone"),
        "{stderr}"
    );
}

#[tokio::test]
async fn resume_takes_paused_rows_only_and_names_retry_for_a_failed_one() {
    let queue = Queue::seeded().await;
    queue
        .run(&["resume", "3"])
        .success()
        .stdout(predicate::str::contains("Resumed 1 queue item(s)"));
    assert_eq!(queue.status("3").await.as_deref(), Some("pending"));

    // A finished file is not queued again, and a running one is left running
    for (id, status) in [("2", "downloading"), ("5", "completed")] {
        queue
            .run(&["resume", id])
            .failure()
            .stderr(predicate::str::contains(status));
        assert_eq!(queue.status(id).await.as_deref(), Some(status));
    }
    queue
        .run(&["resume", "4"])
        .failure()
        .stderr(predicate::str::contains("queue retry"));
    assert_eq!(queue.status("4").await.as_deref(), Some("failed"));
}

#[tokio::test]
async fn retry_takes_failed_rows_only() {
    let queue = Queue::seeded().await;
    queue
        .run(&["retry", "5"])
        .failure()
        .stderr(predicate::str::contains("completed"));
    assert_eq!(queue.status("5").await.as_deref(), Some("completed"));

    queue
        .run(&["retry", "4"])
        .success()
        .stdout(predicate::str::contains("Queued 1 failed item(s) again"));
    assert_eq!(queue.status("4").await.as_deref(), Some("pending"));
}

#[tokio::test]
async fn retry_with_no_ids_takes_every_failed_row() {
    let queue = Queue::seeded().await;
    queue
        .db()
        .await
        .queue()
        .update_status(1, QueueStatus::Failed)
        .await
        .unwrap();
    queue
        .run(&["retry"])
        .success()
        .stdout(predicate::str::contains("Queued 2 failed item(s) again"));
    assert_eq!(queue.status("1").await.as_deref(), Some("pending"));
    assert_eq!(queue.status("4").await.as_deref(), Some("pending"));
    assert_eq!(queue.status("5").await.as_deref(), Some("completed"));

    queue
        .run(&["retry"])
        .success()
        .stdout(predicate::str::contains("No failed items to retry"));
}

#[tokio::test]
async fn good_ids_are_done_and_the_command_still_fails_for_the_bad_one() {
    let queue = Queue::seeded().await;
    queue
        .run(&["pause", "1", "99", "5"])
        .failure()
        .stdout(predicate::str::contains("Paused 1 queue item(s)"))
        .stderr(predicate::str::contains("99"))
        .stderr(predicate::str::contains("completed"));
    assert_eq!(queue.status("1").await.as_deref(), Some("paused"));

    queue
        .run(&["remove", "1", "99"])
        .failure()
        .stdout(predicate::str::contains("Removed 1 file(s) from queue"));
    assert_eq!(queue.status("1").await, None);
}

#[tokio::test]
async fn remove_and_priority_work_on_rows_that_exist() {
    let queue = Queue::seeded().await;
    queue.run(&["priority", "1", "7"]).success();
    assert!(queue
        .rows()
        .await
        .contains(&("1".to_string(), "pending".to_string(), 7)));
    queue.run(&["remove", "5"]).success();
    assert_eq!(queue.status("5").await, None);
    assert_eq!(queue.rows().await.len(), 4);
}
