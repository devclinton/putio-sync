//! What SQLite does with an id that is not a number (feature 069, step 2). No code
//! stores one yet; these are the facts the design for provider-neutral ids rests on
//! (`specs/069-cloud-providers/plan.md`). If one of them stops holding, so does the plan.

use putio_sync_db::models::QueueStatus;
use putio_sync_db::Database;

async fn db() -> (tempfile::TempDir, Database) {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::new(dir.path().join(".putiosync.db"))
        .await
        .unwrap();
    (dir, db)
}

const QUEUE: &str =
    "INSERT INTO download_queue (file_id, filename, file_size, download_url, status) \
     VALUES (?, 'f.mkv', 1, '', 'pending')";

/// The type and the text of the id in the newest queue row
async fn stored(db: &Database) -> (String, String) {
    sqlx::query_as("SELECT typeof(file_id), CAST(file_id AS TEXT) FROM download_queue ORDER BY id DESC LIMIT 1")
        .fetch_one(db.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn a_put_io_id_is_stored_as_the_number_it_is() {
    let (_dir, db) = db().await;
    db.queue()
        .add(7, "f.mkv", 1, "", "", 0, QueueStatus::Pending)
        .await
        .unwrap();
    assert_eq!(stored(&db).await, ("integer".into(), "7".into()));
}

#[tokio::test]
async fn an_id_column_that_is_not_the_row_id_keeps_a_text_id_as_text() {
    let (_dir, db) = db().await;
    sqlx::query(QUEUE)
        .bind("rd:ABCDEF123")
        .execute(db.pool())
        .await
        .unwrap();
    assert_eq!(stored(&db).await, ("text".into(), "rd:ABCDEF123".into()));
    // UNIQUE(file_id) holds for text ids as it does for numbers
    let again = sqlx::query(QUEUE)
        .bind("rd:ABCDEF123")
        .execute(db.pool())
        .await;
    assert!(again.is_err());
    // The row of a numeric id is found as before, and only it
    db.queue()
        .add(7, "f.mkv", 1, "", "", 0, QueueStatus::Pending)
        .await
        .unwrap();
    assert!(db.queue().get_by_file_id(7).await.unwrap().is_some());
}

#[tokio::test]
async fn a_text_id_made_of_digits_would_turn_into_a_number() {
    let (_dir, db) = db().await;
    // Why a provider's text id must carry a prefix: without one, "0123" is stored as
    // the number 123 and the id is lost
    sqlx::query(QUEUE)
        .bind("0123")
        .execute(db.pool())
        .await
        .unwrap();
    assert_eq!(stored(&db).await, ("integer".into(), "123".into()));
}

#[tokio::test]
async fn a_table_keyed_on_the_row_id_refuses_a_text_id() {
    let (_dir, db) = db().await;
    // `file_id INTEGER PRIMARY KEY` is SQLite's row id: such a table has to be rebuilt
    // (or given a second key column) before it can hold a text id. The eight tables
    // declared so are rebuilt since (`id_key_migration.rs`), so the fact is shown on a
    // table declared as they were.
    sqlx::query(
        "CREATE TABLE as_before (file_id INTEGER PRIMARY KEY, item_key TEXT NOT NULL, \
         created_at INTEGER NOT NULL)",
    )
    .execute(db.pool())
    .await
    .unwrap();
    let insert = "INSERT INTO as_before (file_id, item_key, created_at) VALUES (?, 'k', 0)";
    let text = sqlx::query(insert)
        .bind("rd:ABCDEF123")
        .execute(db.pool())
        .await;
    assert!(text.is_err(), "datatype mismatch");
    sqlx::query(insert)
        .bind(7_i64)
        .execute(db.pool())
        .await
        .unwrap();
}

#[tokio::test]
async fn a_key_declared_int_is_not_the_row_id_and_holds_both() {
    let (_dir, db) = db().await;
    // The rebuilt shape the plan proposes for the row-id tables: only the exact type
    // name INTEGER makes a primary key the row id. `INT` keeps numbers as numbers,
    // takes text, and `ON CONFLICT(file_id)` works as it does today.
    sqlx::query("CREATE TABLE rebuilt (file_id INT PRIMARY KEY, item_key TEXT NOT NULL)")
        .execute(db.pool())
        .await
        .unwrap();
    let upsert = "INSERT INTO rebuilt (file_id, item_key) VALUES (?, ?) \
                  ON CONFLICT(file_id) DO UPDATE SET item_key = excluded.item_key";
    for key in ["a", "b"] {
        sqlx::query(upsert)
            .bind(7_i64)
            .bind(key)
            .execute(db.pool())
            .await
            .unwrap();
        sqlx::query(upsert)
            .bind("rd:ABCDEF123")
            .bind(key)
            .execute(db.pool())
            .await
            .unwrap();
    }
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT typeof(file_id), CAST(file_id AS TEXT), item_key FROM rebuilt ORDER BY rowid",
    )
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert_eq!(
        rows,
        [
            ("integer".into(), "7".into(), "b".into()),
            ("text".into(), "rd:ABCDEF123".into(), "b".into()),
        ]
    );
    let found: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM rebuilt WHERE file_id = ?")
        .bind(7_i64)
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(found, 1);
}
