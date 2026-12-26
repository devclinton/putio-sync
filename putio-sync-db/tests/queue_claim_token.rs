//! Each claim of a queue row carries its own token, and a worker settles a failure only
//! on the claim it holds (plan 69)

use putio_sync_db::models::QueueStatus;
use putio_sync_db::Database;

async fn db_with_one_row() -> (tempfile::TempDir, Database) {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::new(dir.path().join("q.db")).await.unwrap();
    db.queue()
        .add(7, "a.mkv", 10, "", "", 0, QueueStatus::Pending)
        .await
        .unwrap();
    (dir, db)
}

async fn status(db: &Database) -> String {
    db.queue().get_by_file_id(7).await.unwrap().unwrap().status
}

#[tokio::test]
async fn every_claim_of_a_row_has_a_new_token() {
    let (_dir, db) = db_with_one_row().await;
    let queue = db.queue();
    let mut seen = std::collections::HashSet::new();
    for _ in 0..20 {
        let item = queue.claim_next_pending().await.unwrap().unwrap();
        assert_ne!(item.claim, 0, "a claimed row has no token");
        assert!(seen.insert(item.claim), "a token was used twice");
        queue.update_status(7, QueueStatus::Pending).await.unwrap();
    }
}

#[tokio::test]
async fn a_failure_is_settled_only_on_the_claim_that_made_it() {
    let (_dir, db) = db_with_one_row().await;
    let queue = db.queue();
    let first = queue.claim_next_pending().await.unwrap().unwrap();
    // Cancelled back to waiting, then claimed by another worker
    queue.update_status(7, QueueStatus::Pending).await.unwrap();
    let second = queue.claim_next_pending().await.unwrap().unwrap();

    assert!(!queue.fail_claimed(7, first.claim).await.unwrap());
    assert_eq!(status(&db).await, "downloading");
    assert!(queue.fail_claimed(7, second.claim).await.unwrap());
    assert_eq!(status(&db).await, "failed");
}

#[tokio::test]
async fn a_removed_and_added_again_row_is_not_settled_by_an_old_claim() {
    let (_dir, db) = db_with_one_row().await;
    let queue = db.queue();
    let old = queue.claim_next_pending().await.unwrap().unwrap();
    queue.remove(7).await.unwrap();
    queue
        .add(7, "a.mkv", 10, "", "", 0, QueueStatus::Pending)
        .await
        .unwrap();
    let new = queue.claim_next_pending().await.unwrap().unwrap();
    assert!(!queue.fail_claimed(7, old.claim).await.unwrap());
    assert_eq!(status(&db).await, "downloading");
    assert!(queue.fail_claimed(7, new.claim).await.unwrap());
}

#[tokio::test]
async fn a_paused_row_is_not_failed_even_by_its_own_claim() {
    let (_dir, db) = db_with_one_row().await;
    let queue = db.queue();
    let item = queue.claim_next_pending().await.unwrap().unwrap();
    queue.update_status(7, QueueStatus::Paused).await.unwrap();
    assert!(!queue.fail_claimed(7, item.claim).await.unwrap());
    assert_eq!(status(&db).await, "paused");
}

/// A database made before the column existed gets it on open, with no claim on its rows
#[tokio::test]
async fn an_old_database_gets_the_column_and_can_be_opened_twice() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.db");
    {
        let db = Database::new(&path).await.unwrap();
        db.queue()
            .add(7, "a.mkv", 10, "", "", 0, QueueStatus::Pending)
            .await
            .unwrap();
        sqlx::query("ALTER TABLE download_queue DROP COLUMN claim")
            .execute(db.pool())
            .await
            .unwrap();
        db.close().await.unwrap();
    }
    let (a, b) = tokio::join!(Database::new(&path), Database::new(&path));
    let (a, _b) = (a.unwrap(), b.unwrap());
    let row = a.queue().get_by_file_id(7).await.unwrap().unwrap();
    assert_eq!(row.claim, 0);
    let claimed = a.queue().claim_next_pending().await.unwrap().unwrap();
    assert_ne!(claimed.claim, 0);
}

/// A finished download takes its row out only under its own claim (plan 71)
#[tokio::test]
async fn a_completion_removes_the_row_only_under_its_claim() {
    let (_dir, db) = db_with_one_row().await;
    let queue = db.queue();
    let first = queue.claim_next_pending().await.unwrap().unwrap();
    queue.update_status(7, QueueStatus::Pending).await.unwrap();
    let second = queue.claim_next_pending().await.unwrap().unwrap();
    assert!(!queue.complete_claimed(7, first.claim).await.unwrap());
    assert_eq!(status(&db).await, "downloading");
    assert!(queue.complete_claimed(7, second.claim).await.unwrap());
    assert!(queue.get_by_file_id(7).await.unwrap().is_none());
}

/// Removed and queued again: the new row has no claim yet, and stays
#[tokio::test]
async fn a_completion_leaves_a_row_queued_again() {
    let (_dir, db) = db_with_one_row().await;
    let queue = db.queue();
    let first = queue.claim_next_pending().await.unwrap().unwrap();
    queue.remove(7).await.unwrap();
    queue
        .add(7, "a.mkv", 10, "", "", 0, QueueStatus::Pending)
        .await
        .unwrap();
    assert!(!queue.complete_claimed(7, first.claim).await.unwrap());
    assert_eq!(status(&db).await, "pending");
}

/// Paused as it finished: the file is there, so the row goes
#[tokio::test]
async fn a_completion_removes_a_row_paused_under_the_same_claim() {
    let (_dir, db) = db_with_one_row().await;
    let queue = db.queue();
    let first = queue.claim_next_pending().await.unwrap().unwrap();
    queue.update_status(7, QueueStatus::Paused).await.unwrap();
    assert!(queue.complete_claimed(7, first.claim).await.unwrap());
    assert!(queue.get_by_file_id(7).await.unwrap().is_none());
}
