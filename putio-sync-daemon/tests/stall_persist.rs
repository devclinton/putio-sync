//! A stalled transfer's age survives a restart (feature 074, step 1): the daemon keeps the
//! stall tracker's records in `transfer_stalls` and reads them back at start.

use std::time::{Duration, SystemTime};

use putio_sync_client::models::Transfer;
use putio_sync_client::RemoteId;
use putio_sync_daemon::daemon::{observe_stalls, save_stalls};
use putio_sync_daemon::{DaemonConfig, PutioDaemon};

const HOUR: Duration = Duration::from_secs(3600);

fn transfer(id: i64, downloaded: i64) -> Transfer {
    serde_json::from_value(serde_json::json!({
        "id": id, "name": format!("t{}", id), "status": "DOWNLOADING",
        "downloaded": downloaded, "availability": 0, "peers_sending_to_us": 0,
        "created_at": "2026-10-26T10:00:00Z", "save_parent_id": 0,
        "estimated_time": null, "seconds_seeding": null, "error_message": null,
        "finished_at": null, "file_id": null
    }))
    .unwrap()
}

/// Whole seconds: what the table keeps
fn start() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

async fn daemon(dir: &tempfile::TempDir) -> PutioDaemon {
    let mut daemon = PutioDaemon::new(DaemonConfig {
        oauth_token: "t".to_string(),
        database_path: Some(dir.path().join(".putiosync.db")),
        stall_threshold: 6 * HOUR,
        ..DaemonConfig::default()
    });
    daemon.initialize().await.unwrap();
    daemon
}

#[tokio::test]
async fn a_stall_keeps_its_start_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let stuck = [transfer(1, 970)];
    {
        let first = daemon(&dir).await;
        let tracker = first.stall_tracker();
        let db = first.get_database().unwrap();
        observe_stalls(&stuck, &tracker, start());
        save_stalls(&db, &tracker).await;
        observe_stalls(&stuck, &tracker, start() + 7 * HOUR);
        assert!(!tracker.first_report(1), "announced before the restart");
        save_stalls(&db, &tracker).await;
    }

    let second = daemon(&dir).await;
    let tracker = second.stall_tracker();
    let stall = tracker.get(1).expect("the stall is read back at start");
    assert_eq!(stall.since, start());
    // The first check after the restart: the age counts from before it
    observe_stalls(&stuck, &tracker, start() + 30 * HOUR);
    assert_eq!(tracker.get(1).unwrap().since, start());
    assert!(
        !tracker.first_report(1),
        "a stall announced before the restart is not announced again"
    );
}

#[tokio::test]
async fn a_finished_transfer_is_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let first = daemon(&dir).await;
    let tracker = first.stall_tracker();
    let db = first.get_database().unwrap();
    observe_stalls(&[transfer(1, 970), transfer(2, 5)], &tracker, start());
    save_stalls(&db, &tracker).await;
    assert_eq!(db.stalls().all().await.unwrap().len(), 2);

    observe_stalls(&[transfer(2, 6)], &tracker, start() + HOUR);
    save_stalls(&db, &tracker).await;
    let rows = db.stalls().all().await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].transfer_id, RemoteId::from(2));
    assert_eq!(rows[0].downloaded, 6);
}

#[tokio::test]
async fn keep_waiting_set_while_stopped_is_read_at_start() {
    let dir = tempfile::tempdir().unwrap();
    {
        let first = daemon(&dir).await;
        let tracker = first.stall_tracker();
        let db = first.get_database().unwrap();
        observe_stalls(&[transfer(1, 970)], &tracker, start());
        save_stalls(&db, &tracker).await;
        // The CLI writes the table directly when no daemon is running
        assert!(db
            .stalls()
            .set_keep_waiting(&RemoteId::from(1), true)
            .await
            .unwrap());
    }
    let second = daemon(&dir).await;
    let db = second.get_database().unwrap();
    // Bytes move: the record is written again, and Keep waiting stays
    observe_stalls(
        &[transfer(1, 2_000)],
        &second.stall_tracker(),
        start() + HOUR,
    );
    save_stalls(&db, &second.stall_tracker()).await;
    assert!(db.stalls().all().await.unwrap()[0].keep_waiting);
}
