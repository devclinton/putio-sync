//! The daily empty-folder cleanup, and the Put.io storage loop (feature 033)
//!
//! A loop sleeps until the configured time of day (at most [`TICK`], so a changed setting
//! is seen) and runs the cleanup when that time falls between the previous check and now. Missed runs (the daemon was down)
//! are not caught up, and the settings are read again at every check, so a change from the
//! Settings page applies from the next crossing.

use chrono::{Local, NaiveDate, NaiveDateTime, NaiveTime};
use putio_sync_core::cleanup::{CleanupError, CleanupTrigger, EmptyFolderCleanup};
use putio_sync_storage::{StorageError, StorageService};
use std::sync::Arc;
use std::time::Duration;
use tracing::{debug, info, warn};

/// The longest the loops sleep: how soon a setting changed from the Settings page is seen.
/// A due run wakes the loop at its time, so this does not delay runs.
pub const TICK: Duration = Duration::from_secs(5 * 60);
/// How often the storage gauges are read from Put.io
pub const STORAGE_REFRESH: Duration = Duration::from_secs(15 * 60);

/// The date whose run is due when the clock moved from `prev` to `now`: `run_at` on that
/// date lies in `(prev, now]` and that date has not run yet (`last_run`). Times are local
/// and naive, so a DST gap still crosses `run_at`, and a DST overlap that crosses it twice
/// runs once.
pub fn due_date(
    prev: NaiveDateTime,
    now: NaiveDateTime,
    run_at: NaiveTime,
    last_run: Option<NaiveDate>,
) -> Option<NaiveDate> {
    [prev.date(), now.date()].into_iter().find(|&date| {
        let at = date.and_time(run_at);
        prev < at && at <= now && last_run != Some(date)
    })
}

/// How long to sleep from `now`: until the next `run_at` when one is given, at most
/// [`TICK`], at least a second
pub fn sleep_until_due(now: NaiveDateTime, run_at: Option<NaiveTime>) -> Duration {
    let until_run = run_at.and_then(|run_at| {
        let today = now.date().and_time(run_at);
        let next = if today > now {
            today
        } else {
            today + chrono::Duration::days(1)
        };
        (next - now).to_std().ok()
    });
    until_run
        .map_or(TICK, |d| d.min(TICK))
        .max(Duration::from_secs(1))
}

/// Run the cleanup once a day while `[cleanup] enabled`; never returns
pub async fn run_daily(cleanup: Arc<EmptyFolderCleanup>) {
    // Starting from now means no catch-up run
    let mut prev = Local::now().naive_local();
    let mut last_run = None;
    loop {
        let config = cleanup.config();
        let run_at = if config.enabled {
            config.run_time().ok()
        } else {
            None
        };
        tokio::time::sleep(sleep_until_due(Local::now().naive_local(), run_at)).await;
        let now = Local::now().naive_local();
        let config = cleanup.config();
        if config.enabled {
            match config.run_time() {
                Ok(run_at) => {
                    if let Some(date) = due_date(prev, now, run_at, last_run) {
                        last_run = Some(date);
                        run_once(&cleanup).await;
                    }
                }
                Err(e) => warn!("Daily empty-folder cleanup skipped: {}", e),
            }
        }
        prev = now;
    }
}

async fn run_once(cleanup: &EmptyFolderCleanup) {
    info!("Daily empty-folder cleanup starting");
    match cleanup.run(CleanupTrigger::Schedule, false).await {
        Ok(_) => {}
        Err(CleanupError::AlreadyRunning) => {
            info!("Daily empty-folder cleanup skipped: a manual run is in progress")
        }
        // Already logged and counted by the service
        Err(_) => {}
    }
}

/// Refresh the Put.io storage gauges every [`STORAGE_REFRESH`], and run the automatic
/// free-up at `[storage] run_at` while `auto_free` is on; never returns
pub async fn run_storage(storage: Arc<StorageService>) {
    let mut prev = Local::now().naive_local();
    let mut last_run = None;
    let mut refreshed: Option<tokio::time::Instant> = None;
    loop {
        if refreshed.is_none_or(|at| at.elapsed() >= STORAGE_REFRESH) {
            refreshed = Some(tokio::time::Instant::now());
            if let Err(e) = storage.refresh().await {
                debug!("Could not read Put.io storage: {}", e);
            }
            // The storage budget (feature 064): does nothing unless it is turned on
            match storage.budget_run().await {
                Ok(_) => {}
                Err(StorageError::AlreadyRunning) => {
                    info!("Storage budget check skipped: a free-up is in progress")
                }
                Err(e) => warn!("Storage budget check failed: {}", e),
            }
        }
        let config = storage.config();
        let run_at = if config.auto_free {
            config.run_time().ok()
        } else {
            None
        };
        tokio::time::sleep(sleep_until_due(Local::now().naive_local(), run_at)).await;
        let now = Local::now().naive_local();
        let config = storage.config();
        if config.auto_free {
            match config.run_time() {
                Ok(run_at) => {
                    if let Some(date) = due_date(prev, now, run_at, last_run) {
                        last_run = Some(date);
                        auto_free_once(&storage).await;
                    }
                }
                Err(e) => warn!("Automatic Put.io free-up skipped: {}", e),
            }
        }
        prev = now;
    }
}

async fn auto_free_once(storage: &StorageService) {
    info!("Automatic Put.io free-up check starting");
    match storage.auto_run().await {
        Ok(_) => {}
        Err(StorageError::AlreadyRunning) => {
            info!("Automatic Put.io free-up skipped: a manual run is in progress")
        }
        Err(e) => warn!("Automatic Put.io free-up failed: {}", e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(date: &str, time: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(&format!("{date} {time}"), "%Y-%m-%d %H:%M:%S").unwrap()
    }

    fn time(t: &str) -> NaiveTime {
        NaiveTime::parse_from_str(t, "%H:%M").unwrap()
    }

    fn day(d: &str) -> NaiveDate {
        d.parse().unwrap()
    }

    #[test]
    fn sleeps_until_the_run_time_but_never_past_the_tick() {
        let now = at("2026-10-26", "02:59:30");
        assert_eq!(
            sleep_until_due(now, Some(time("03:00"))),
            Duration::from_secs(30)
        );
        // Tomorrow's run is far off: wake after one tick to see setting changes
        assert_eq!(sleep_until_due(now, Some(time("02:00"))), TICK);
        // Disabled
        assert_eq!(sleep_until_due(now, None), TICK);
        // Right on the run time: the next one is tomorrow
        assert_eq!(
            sleep_until_due(at("2026-10-26", "03:00:00"), Some(time("03:00"))),
            TICK
        );
    }

    #[test]
    fn due_when_run_time_is_crossed() {
        let due = due_date(
            at("2026-10-26", "02:59:50"),
            at("2026-10-26", "03:00:20"),
            time("03:00"),
            None,
        );
        assert_eq!(due, Some(day("2026-10-26")));
    }

    #[test]
    fn due_exactly_at_run_time_but_not_just_after() {
        let run_at = time("03:00");
        assert_eq!(
            due_date(
                at("2026-10-26", "02:59:30"),
                at("2026-10-26", "03:00:00"),
                run_at,
                None
            ),
            Some(day("2026-10-26"))
        );
        assert_eq!(
            due_date(
                at("2026-10-26", "03:00:00"),
                at("2026-10-26", "03:00:30"),
                run_at,
                None
            ),
            None
        );
    }

    #[test]
    fn due_across_midnight() {
        let due = due_date(
            at("2026-10-26", "23:59:50"),
            at("2026-10-27", "00:00:20"),
            time("00:00"),
            None,
        );
        assert_eq!(due, Some(day("2026-10-27")));

        let due = due_date(
            at("2026-10-26", "23:59:40"),
            at("2026-10-27", "00:00:10"),
            time("23:59"),
            None,
        );
        assert_eq!(due, None);
        let due = due_date(
            at("2026-10-26", "23:58:50"),
            at("2026-10-27", "00:00:10"),
            time("23:59"),
            None,
        );
        assert_eq!(due, Some(day("2026-10-26")));
    }

    #[test]
    fn no_catch_up_after_start() {
        // Started at 10:00: the 03:00 run is not made up
        let due = due_date(
            at("2026-10-26", "10:00:00"),
            at("2026-10-26", "10:00:30"),
            time("03:00"),
            None,
        );
        assert_eq!(due, None);
    }

    #[test]
    fn not_twice_on_one_date() {
        let due = due_date(
            at("2026-10-26", "02:59:50"),
            at("2026-10-26", "03:00:20"),
            time("03:00"),
            Some(day("2026-10-26")),
        );
        assert_eq!(due, None);
    }

    #[test]
    fn dst_gap_still_runs() {
        // Clocks jump from 02:00 to 03:00; 02:30 never shows but is crossed
        let due = due_date(
            at("2026-03-29", "01:59:50"),
            at("2026-03-29", "03:00:20"),
            time("02:30"),
            None,
        );
        assert_eq!(due, Some(day("2026-03-29")));
    }

    #[test]
    fn dst_overlap_runs_once() {
        let run_at = time("02:30");
        let first = due_date(
            at("2026-10-25", "02:29:50"),
            at("2026-10-25", "02:30:20"),
            run_at,
            None,
        );
        assert_eq!(first, Some(day("2026-10-25")));
        // Clocks go back from 03:00 to 02:00, then 02:30 comes round again
        assert_eq!(
            due_date(
                at("2026-10-25", "02:59:50"),
                at("2026-10-25", "02:00:20"),
                run_at,
                first
            ),
            None
        );
        assert_eq!(
            due_date(
                at("2026-10-25", "02:29:50"),
                at("2026-10-25", "02:30:20"),
                run_at,
                first
            ),
            None
        );
    }

    mod auto_free {
        //! `auto_free_once`, the daily free-up the storage loop runs: against a mock
        //! Put.io and a temp database, never a real account
        use super::super::auto_free_once;
        use mockito::{Matcher, Mock, Server, ServerGuard};
        use putio_sync_client::{PutioApiClient, RetryPolicy};
        use putio_sync_core::config::Config;
        use putio_sync_db::models::DownloadStatus;
        use putio_sync_db::Database;
        use putio_sync_storage::StorageService;
        use std::sync::{mpsc, Arc, Mutex};
        use tempfile::TempDir;

        const GB: i64 = 1 << 30;

        struct World {
            server: ServerGuard,
            dir: TempDir,
            db: Arc<Database>,
            storage: Arc<StorageService>,
        }

        impl World {
            async fn new() -> Self {
                let server = Server::new_async().await;
                let dir = TempDir::new().unwrap();
                let db = Arc::new(Database::new(dir.path().join("test.db")).await.unwrap());
                let client = Arc::new(
                    PutioApiClient::with_base_url("t".into(), server.url()).with_retry_policy(
                        RetryPolicy {
                            max_attempts: 1,
                            ..RetryPolicy::default()
                        },
                    ),
                );
                let mut config = Config::default();
                config.storage.auto_free = true;
                config.download.target_directory = dir.path().to_path_buf();
                let storage = Arc::new(StorageService::from_config(
                    client,
                    Some(db.clone()),
                    &config,
                ));
                Self {
                    server,
                    dir,
                    db,
                    storage,
                }
            }

            fn account_body(size: i64, used: i64) -> String {
                format!(
                    r#"{{"status":"OK","info":{{"user_id":1,"username":"u","mail":"m",
                       "account_active":true,"disk":{{"size":{size},"used":{used},"avail":{}}}}}}}"#,
                    size - used
                )
            }

            async fn account(&mut self, size: i64, used: i64) -> Mock {
                self.server
                    .mock("GET", "/account/info")
                    .with_body(Self::account_body(size, used))
                    .create_async()
                    .await
            }

            /// `f{id}.mkv` of `size` bytes in the root, downloaded, on disk (sparse) and
            /// checked against Put.io's CRC32, so the free-up may delete it
            async fn verified_download(&mut self, id: i64, size: i64) {
                let file = format!(
                    r#"{{"id":{id},"name":"f{id}.mkv","size":{size},"file_type":"VIDEO",
                       "parent_id":0,"is_folder":false,"is_shared":false,
                       "created_at":"2026-01-01T00:00:00"}}"#
                );
                self.server
                    .mock("GET", "/files/list?parent_id=0")
                    .with_body(format!(
                        r#"{{"status":"OK","files":[{file}],"parent":{{"id":0,"name":"root",
                           "size":0,"file_type":"FOLDER","parent_id":null,"is_folder":true}}}}"#
                    ))
                    .create_async()
                    .await;
                self.server
                    .mock("GET", "/transfers/list")
                    .with_body(r#"{"status":"OK","transfers":[]}"#)
                    .create_async()
                    .await;
                self.server
                    .mock("GET", format!("/files/{id}").as_str())
                    .with_body(format!(r#"{{"status":"OK","file":{file}}}"#))
                    .create_async()
                    .await;
                let path = self.dir.path().join(format!("f{id}.mkv"));
                std::fs::File::create(&path)
                    .unwrap()
                    .set_len(size as u64)
                    .unwrap();
                let row = self
                    .db
                    .downloads()
                    .insert(
                        id,
                        &format!("f{id}.mkv"),
                        size,
                        &path.to_string_lossy(),
                        DownloadStatus::Completed,
                    )
                    .await
                    .unwrap();
                self.db
                    .downloads()
                    .set_verified(row, Some("0badc0de"), "crc32")
                    .await
                    .unwrap();
            }

            /// Any delete at all; `expect(0)` it to show nothing was deleted
            async fn any_delete(&mut self) -> Mock {
                self.server
                    .mock("POST", "/files/delete")
                    .with_body(r#"{"status":"OK"}"#)
                    .create_async()
                    .await
            }
        }

        #[tokio::test]
        #[cfg_attr(windows, ignore = "set_len makes real, not sparse, files on Windows")]
        async fn low_space_deletes_the_verified_download_and_records_a_schedule_run() {
            let mut w = World::new().await;
            w.account(100 * GB, 95 * GB).await;
            w.verified_download(1, 20 * GB).await;
            let delete = w
                .server
                .mock("POST", "/files/delete")
                .match_body(Matcher::Json(serde_json::json!({ "file_ids": "1" })))
                .with_body(r#"{"status":"OK"}"#)
                .expect(1)
                .create_async()
                .await;

            auto_free_once(&w.storage).await;

            delete.assert_async().await;
            let runs = w.storage.runs(5).await.unwrap();
            assert_eq!(runs.len(), 1);
            assert_eq!(runs[0].trigger, "schedule");
        }

        #[tokio::test]
        async fn a_failed_account_read_deletes_nothing_and_returns() {
            let mut w = World::new().await;
            let account = w
                .server
                .mock("GET", "/account/info")
                .with_status(500)
                .expect(1)
                .create_async()
                .await;
            let delete = w.any_delete().await.expect(0);

            auto_free_once(&w.storage).await;

            account.assert_async().await;
            delete.assert_async().await;
            assert!(w.storage.runs(5).await.unwrap().is_empty());
        }

        #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
        async fn a_run_in_progress_makes_the_scheduled_run_skip() {
            let mut w = World::new().await;
            // The first run holds the lock while its account read is held open; the
            // account reads 50% free, so it deletes nothing once let go
            let (started_tx, started_rx) = mpsc::channel::<()>();
            let (release_tx, release_rx) = mpsc::channel::<()>();
            let started_tx = Mutex::new(started_tx);
            let release_rx = Mutex::new(release_rx);
            let account = w
                .server
                .mock("GET", "/account/info")
                .with_body_from_request(move |_| {
                    // Errors are ignored: a failing test drops the other ends, and a
                    // panic here would abort the whole test binary
                    let _ = started_tx.lock().map(|tx| tx.send(()));
                    let _ = release_rx
                        .lock()
                        .map(|rx| rx.recv_timeout(std::time::Duration::from_secs(30)));
                    World::account_body(100 * GB, 50 * GB).into_bytes()
                })
                .expect(1)
                .create_async()
                .await;
            let delete = w.any_delete().await.expect(0);

            let first = tokio::spawn({
                let storage = w.storage.clone();
                async move { storage.auto_run().await }
            });
            tokio::task::spawn_blocking(move || {
                started_rx
                    .recv_timeout(std::time::Duration::from_secs(10))
                    .expect("the first run reached the account read")
            })
            .await
            .unwrap();

            // Returns at once: no second account read, no delete
            tokio::time::timeout(
                std::time::Duration::from_secs(10),
                auto_free_once(&w.storage),
            )
            .await
            .expect("the skipped run returns without waiting for the first");

            release_tx.send(()).unwrap();
            assert!(first.await.unwrap().unwrap().is_none());
            account.assert_async().await;
            delete.assert_async().await;
        }
    }
}
