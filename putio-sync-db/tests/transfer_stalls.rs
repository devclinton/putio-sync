//! The stalled-transfer record (feature 074): one row per watched transfer, kept across
//! restarts.

use putio_sync_client::RemoteId;
use putio_sync_db::{Database, StallRow};

async fn db() -> (tempfile::TempDir, Database) {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::new(dir.path().join(".putiosync.db"))
        .await
        .unwrap();
    (dir, db)
}

fn row(id: RemoteId) -> StallRow {
    StallRow {
        transfer_id: id,
        hash: Some("0123456789abcdef0123456789abcdef01234567".into()),
        downloaded: 1_234_567,
        changed_at: 1_765_000_000,
        stalled: true,
        reason: Some("availability:0".into()),
        readds: 1,
        keep_waiting: false,
        action: Some("notified".into()),
        acted_at: Some(1_765_600_000),
    }
}

#[tokio::test]
async fn a_fresh_database_has_no_rows() {
    let (_dir, db) = db().await;
    assert!(db.stalls().all().await.unwrap().is_empty());
}

#[tokio::test]
async fn upsert_keeps_every_column() {
    let (_dir, db) = db().await;
    let saved = row(RemoteId::from(109630166));
    db.stalls().upsert(&saved).await.unwrap();
    assert_eq!(db.stalls().all().await.unwrap(), vec![saved]);
}

#[tokio::test]
async fn upsert_replaces_the_row() {
    let (_dir, db) = db().await;
    let mut saved = row(RemoteId::from(1));
    db.stalls().upsert(&saved).await.unwrap();
    saved.downloaded = 2_000_000;
    saved.stalled = false;
    saved.reason = None;
    saved.action = None;
    saved.acted_at = None;
    saved.hash = None;
    db.stalls().upsert(&saved).await.unwrap();
    assert_eq!(db.stalls().all().await.unwrap(), vec![saved]);
}

#[tokio::test]
async fn a_text_id_and_a_number_id_both_round_trip() {
    let (_dir, db) = db().await;
    let rd = "rd:ABCDEF123".parse::<RemoteId>().unwrap();
    let putio = RemoteId::from(42);
    db.stalls().upsert(&row(rd.clone())).await.unwrap();
    db.stalls().upsert(&row(putio.clone())).await.unwrap();
    let mut ids: Vec<RemoteId> = db
        .stalls()
        .all()
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.transfer_id)
        .collect();
    ids.sort_by_key(|id| id.to_string());
    assert_eq!(ids, vec![putio, rd]);
}

#[tokio::test]
async fn delete_removes_only_that_row() {
    let (_dir, db) = db().await;
    db.stalls().upsert(&row(RemoteId::from(1))).await.unwrap();
    db.stalls().upsert(&row(RemoteId::from(2))).await.unwrap();
    db.stalls().delete(&RemoteId::from(1)).await.unwrap();
    let left: Vec<RemoteId> = db
        .stalls()
        .all()
        .await
        .unwrap()
        .into_iter()
        .map(|r| r.transfer_id)
        .collect();
    assert_eq!(left, vec![RemoteId::from(2)]);
    // Deleting a row that is not there is not an error
    db.stalls().delete(&RemoteId::from(9)).await.unwrap();
}

#[tokio::test]
async fn keep_waiting_and_action_update_one_row() {
    let (_dir, db) = db().await;
    let id = RemoteId::from(7);
    let mut saved = row(id.clone());
    saved.action = None;
    saved.acted_at = None;
    db.stalls().upsert(&saved).await.unwrap();

    assert!(db.stalls().set_keep_waiting(&id, true).await.unwrap());
    db.stalls()
        .record_action(&id, "cancelled", 1_765_700_000)
        .await
        .unwrap();
    let got = db.stalls().all().await.unwrap().remove(0);
    assert!(got.keep_waiting);
    assert_eq!(got.action.as_deref(), Some("cancelled"));
    assert_eq!(got.acted_at, Some(1_765_700_000));

    // No row: nothing to set
    assert!(!db
        .stalls()
        .set_keep_waiting(&RemoteId::from(8), true)
        .await
        .unwrap());
}

#[tokio::test]
async fn the_key_takes_text_ids() {
    let (_dir, db) = db().await;
    let sql: (String,) = sqlx::query_as(
        "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'transfer_stalls'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert!(
        sql.0.contains("transfer_id INT PRIMARY KEY NOT NULL"),
        "{}",
        sql.0
    );
}

#[tokio::test]
async fn readds_are_found_by_hash_for_a_new_id() {
    let (_dir, db) = db().await;
    let old = row(RemoteId::from(1));
    db.stalls().upsert(&old).await.unwrap();
    let found = db
        .stalls()
        .by_hash("0123456789ABCDEF0123456789ABCDEF01234567")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.readds, 1);
    // The re-added transfer's row carries the count on
    let mut new = row(RemoteId::from(2));
    new.readds = found.readds + 1;
    db.stalls().upsert(&new).await.unwrap();
    assert_eq!(
        db.stalls()
            .by_hash(old.hash.as_deref().unwrap())
            .await
            .unwrap()
            .unwrap()
            .transfer_id,
        RemoteId::from(2)
    );
    assert!(db.stalls().by_hash("ffff").await.unwrap().is_none());
}

#[tokio::test]
async fn migrate_adds_the_table_to_an_existing_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".putiosync.db");
    {
        let db = Database::new(&path).await.unwrap();
        // A database from before 074
        sqlx::query("DROP TABLE transfer_stalls")
            .execute(db.pool())
            .await
            .unwrap();
    }
    let db = Database::new(&path).await.unwrap();
    db.stalls().upsert(&row(RemoteId::from(1))).await.unwrap();
    assert_eq!(db.stalls().all().await.unwrap().len(), 1);
}
