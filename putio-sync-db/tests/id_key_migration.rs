//! The rebuild of the eight tables keyed on a file or transfer id (feature 069).
//!
//! A database as the previous version left it is opened by this one: every row, index
//! and trigger survives, numbers stay numbers, a second open changes nothing, the keys
//! take a text id afterwards, and the previous version's statements still work on the
//! result (the downgrade).
//!
//! `PREVIOUS` holds the eight `CREATE TABLE` statements as they were before this change
//! (origin/main at c3dbf56). No other table's schema changed, so a database of the
//! previous version is this version's with those eight tables as they were.

use putio_sync_client::RemoteId;
use putio_sync_db::models::{DownloadStatus, HistoryAction, QueueStatus};
use putio_sync_db::Database;
use sqlx::{Row, SqlitePool};

/// An id that does not fit in 32 bits, as Put.io's do
const BIG: i64 = 1_234_567_890_123;

const PREVIOUS: [(&str, &str); 8] = [
    (
        "download_sources",
        "CREATE TABLE IF NOT EXISTS download_sources (
            file_id INTEGER PRIMARY KEY,
            transfer_id INTEGER,
            source_type TEXT CHECK(source_type IN ('torrent', 'url', 'other')),
            tracker_host TEXT,
            is_private INTEGER NOT NULL DEFAULT 0,
            origin TEXT NOT NULL CHECK(origin IN ('watch', 'manual', 'putio', 'unknown')),
            watch_folder TEXT,
            putio_folder TEXT,
            recorded_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
        )",
    ),
    (
        "transfer_origins",
        "CREATE TABLE IF NOT EXISTS transfer_origins (
            transfer_id INTEGER PRIMARY KEY,
            origin TEXT NOT NULL CHECK(origin IN ('watch', 'manual')),
            watch_folder TEXT,
            recorded_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
        )",
    ),
    (
        "rule_decisions",
        "CREATE TABLE IF NOT EXISTS rule_decisions (
            file_id INTEGER PRIMARY KEY,
            filename TEXT NOT NULL,
            folder_path TEXT NOT NULL,
            decision TEXT NOT NULL CHECK(decision IN ('blocked', 'skipped', 'deleted')),
            reason TEXT NOT NULL,
            rule_path TEXT,
            decided_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
        )",
    ),
    (
        "stream_files",
        "CREATE TABLE IF NOT EXISTS stream_files (
            file_id INTEGER PRIMARY KEY,
            filename TEXT NOT NULL,
            folder_path TEXT NOT NULL,
            size INTEGER NOT NULL,
            pending TEXT NOT NULL,
            attempts INTEGER NOT NULL DEFAULT 0,
            last_error TEXT,
            first_seen TIMESTAMP DEFAULT CURRENT_TIMESTAMP
        )",
    ),
    (
        "organise_moves",
        "CREATE TABLE IF NOT EXISTS organise_moves (
            file_id INTEGER PRIMARY KEY,
            kind TEXT NOT NULL,
            from_folder TEXT NOT NULL,
            from_name TEXT NOT NULL,
            to_folder TEXT NOT NULL,
            to_name TEXT NOT NULL,
            by_plugin INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL DEFAULT 'planned',
            from_parent_id INTEGER,
            error TEXT,
            created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP,
            updated_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
        )",
    ),
    (
        "pipeline_holds",
        "CREATE TABLE IF NOT EXISTS pipeline_holds (
            transfer_id INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            held_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
        )",
    ),
    (
        "transfer_choices",
        "CREATE TABLE IF NOT EXISTS transfer_choices (
            transfer_id INTEGER PRIMARY KEY,
            root_file_id INTEGER,
            others TEXT NOT NULL DEFAULT 'download' CHECK(others IN ('download', 'skip')),
            pending INTEGER NOT NULL DEFAULT 0,
            chosen_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP
        )",
    ),
    (
        "pipeline_deferred_deletes",
        "CREATE TABLE IF NOT EXISTS pipeline_deferred_deletes (
            file_id INTEGER PRIMARY KEY,
            item_key TEXT NOT NULL,
            created_at INTEGER NOT NULL
        )",
    ),
];

/// The previous version's indexes on those tables, and a trigger of the user's own to
/// show a rebuild keeps what it did not make
const PREVIOUS_EXTRAS: [&str; 3] = [
    "CREATE INDEX IF NOT EXISTS idx_rule_decisions_decided_at ON rule_decisions(decided_at)",
    "CREATE INDEX IF NOT EXISTS idx_download_sources_transfer_id ON download_sources(transfer_id)",
    "CREATE TRIGGER IF NOT EXISTS own_trigger AFTER DELETE ON pipeline_holds \
     BEGIN SELECT 1; END",
];

/// The previous version's write to each table, with the key bound twice in a row by the
/// caller: once new, once in conflict with itself
const PREVIOUS_WRITES: [(&str, &str); 8] = [
    (
        "download_sources",
        "INSERT INTO download_sources (file_id, transfer_id, origin) VALUES (?, 5, 'manual')
         ON CONFLICT(file_id) DO UPDATE SET transfer_id = excluded.transfer_id,
         recorded_at = CURRENT_TIMESTAMP",
    ),
    (
        "transfer_origins",
        "INSERT INTO transfer_origins (transfer_id, origin, watch_folder) VALUES (?, 'watch', '/w')
         ON CONFLICT(transfer_id) DO UPDATE SET origin = excluded.origin,
         watch_folder = excluded.watch_folder",
    ),
    (
        "rule_decisions",
        "INSERT INTO rule_decisions (file_id, filename, folder_path, decision, reason, rule_path)
         VALUES (?, 'f', '/', 'skipped', 'r', NULL)
         ON CONFLICT(file_id) DO UPDATE SET filename = excluded.filename,
         decided_at = CURRENT_TIMESTAMP",
    ),
    (
        "stream_files",
        "INSERT INTO stream_files (file_id, filename, folder_path, size, pending)
         VALUES (?, 'f', '/', 1, 'a b') ON CONFLICT(file_id) DO NOTHING",
    ),
    (
        "organise_moves",
        "INSERT INTO organise_moves
         (file_id, kind, from_folder, from_name, to_folder, to_name, by_plugin, status)
         VALUES (?, 'movie', '/a', 'a', '/b', 'b', 0, 'planned')
         ON CONFLICT(file_id) DO NOTHING",
    ),
    (
        "pipeline_holds",
        "INSERT OR IGNORE INTO pipeline_holds (transfer_id, name) VALUES (?, 'held')",
    ),
    (
        "transfer_choices",
        "INSERT INTO transfer_choices (transfer_id, root_file_id, others, pending)
         VALUES (?, NULL, 'skip', 1)
         ON CONFLICT(transfer_id) DO UPDATE SET
         root_file_id = COALESCE(excluded.root_file_id, transfer_choices.root_file_id),
         others = excluded.others, pending = excluded.pending, chosen_at = CURRENT_TIMESTAMP",
    ),
    (
        "pipeline_deferred_deletes",
        "INSERT OR IGNORE INTO pipeline_deferred_deletes (file_id, item_key, created_at) \
         VALUES (?, 'k', 1)",
    ),
];

fn key_of(table: &str) -> &'static str {
    match table {
        "transfer_origins" | "pipeline_holds" | "transfer_choices" => "transfer_id",
        _ => "file_id",
    }
}

/// Every table's rows, each value with its storage type, in key order
async fn dump(pool: &SqlitePool) -> Vec<String> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' \
         ORDER BY name",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let mut out = Vec::new();
    for table in tables {
        let columns: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT name FROM pragma_table_info('{table}') ORDER BY cid"
        )))
        .fetch_all(pool)
        .await
        .unwrap();
        let each: Vec<String> = columns
            .iter()
            .map(|c| format!("'{c}=' || typeof({c}) || ':' || quote({c})"))
            .collect();
        let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT {} FROM {table} ORDER BY 1",
            each.join(" || ' ' || ")
        )))
        .fetch_all(pool)
        .await
        .unwrap();
        out.push(format!("{table}: {} rows", rows.len()));
        out.extend(rows.into_iter().map(|r| format!("{table}: {r}")));
    }
    out
}

/// The indexes and triggers with SQL of their own, by name
async fn extras(pool: &SqlitePool) -> Vec<(String, String, String)> {
    sqlx::query_as(
        "SELECT name, tbl_name, sql FROM sqlite_master \
         WHERE type IN ('index', 'trigger') AND sql IS NOT NULL ORDER BY name",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn table_sql(pool: &SqlitePool, table: &str) -> String {
    sqlx::query_scalar("SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?")
        .bind(table)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn schema_version(pool: &SqlitePool) -> i64 {
    sqlx::query_scalar("PRAGMA schema_version")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A database of the previous version with rows in each of the eight tables and in the
/// queue, the downloads and the history
async fn previous(path: &std::path::Path) {
    let db = Database::new(path).await.unwrap();
    let pool = db.pool();
    for (table, create) in PREVIOUS {
        sqlx::query(sqlx::AssertSqlSafe(format!("DROP TABLE {table}")))
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(create).execute(pool).await.unwrap();
        assert!(table_sql(pool, table).await.contains("INTEGER PRIMARY KEY"));
    }
    for sql in PREVIOUS_EXTRAS {
        sqlx::query(sql).execute(pool).await.unwrap();
    }
    // Out of key order, so the copy's order is seen to be the key's
    for id in [BIG, 3, 77] {
        for (_, write) in PREVIOUS_WRITES {
            sqlx::query(write).bind(id).execute(pool).await.unwrap();
        }
    }
    sqlx::query("UPDATE organise_moves SET from_parent_id = ?, error = 'e', status = 'failed'")
        .bind(BIG + 9)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE transfer_choices SET root_file_id = ? WHERE transfer_id = 3")
        .bind(BIG + 1)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO transfer_choice_files (transfer_id, path, wanted) VALUES (3, 'a/b.mkv', 0)",
    )
    .execute(pool)
    .await
    .unwrap();
    db.queue()
        .add(BIG, "f.mkv", 1, "", "", 0, QueueStatus::Pending)
        .await
        .unwrap();
    db.downloads()
        .insert(BIG, "f.mkv", 1, "/d/f.mkv", DownloadStatus::Completed)
        .await
        .unwrap();
    db.history()
        .insert(BIG, "f.mkv", 1, HistoryAction::Downloaded, None, None)
        .await
        .unwrap();
    db.close().await.unwrap();
}

#[tokio::test]
async fn a_previous_database_is_rebuilt_whole_once_and_still_serves_the_previous_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".putiosync.db");
    previous(&path).await;

    // What the previous version left, read without migrating
    let raw = SqlitePool::connect(&format!("sqlite://{}", path.display()))
        .await
        .unwrap();
    let rows_before = dump(&raw).await;
    let extras_before = extras(&raw).await;
    raw.close().await;
    assert!(rows_before.contains(&"pipeline_holds: 3 rows".to_string()));
    assert_eq!(
        extras_before
            .iter()
            .filter(|e| e.0 == "own_trigger")
            .count(),
        1
    );

    // This version opens it
    let db = Database::new(&path).await.unwrap();
    let pool = db.pool();
    for (table, _) in PREVIOUS {
        let sql = table_sql(pool, table).await;
        assert!(sql.contains("INT PRIMARY KEY NOT NULL"), "{sql}");
        assert!(!sql.contains("INTEGER PRIMARY KEY"), "{sql}");
        assert!(!sql.contains("_new"), "{sql}");
    }
    assert_eq!(dump(pool).await, rows_before, "a row changed");
    assert_eq!(
        extras(pool).await,
        extras_before,
        "an index or trigger changed"
    );
    let leftover: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE name LIKE '%\\_new' ESCAPE '\\'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(leftover, 0);
    assert!(sqlx::query("PRAGMA foreign_key_check")
        .fetch_all(pool)
        .await
        .unwrap()
        .is_empty());
    let integrity: String = sqlx::query_scalar("PRAGMA integrity_check")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(integrity, "ok");
    let fk: i64 = sqlx::query_scalar("PRAGMA foreign_keys")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(fk, 1, "foreign keys are back on");
    // Without an ORDER BY the rows still come in key order
    let ids: Vec<i64> = sqlx::query_scalar("SELECT transfer_id FROM pipeline_holds")
        .fetch_all(pool)
        .await
        .unwrap();
    assert_eq!(ids, [3, 77, BIG]);
    // The repositories read what was there
    assert!(db.holds().is_held(BIG).await.unwrap());
    assert_eq!(
        db.choices().get(3).await.unwrap().unwrap().root_file_id,
        Some(Into::into(BIG + 1))
    );
    let version = schema_version(pool).await;
    db.close().await.unwrap();

    // A second open rebuilds nothing
    let db = Database::new(&path).await.unwrap();
    let pool = db.pool();
    assert_eq!(
        schema_version(pool).await,
        version,
        "the schema was touched again"
    );
    assert_eq!(dump(pool).await, rows_before);
    assert_eq!(extras(pool).await, extras_before);

    // The previous version on the rebuilt database: its CREATE statements change
    // nothing, and its writes hit the same conflicts and add the same rows
    for (table, create) in PREVIOUS {
        sqlx::query(create).execute(pool).await.unwrap();
        assert!(table_sql(pool, table)
            .await
            .contains("INT PRIMARY KEY NOT NULL"));
    }
    for sql in PREVIOUS_EXTRAS {
        sqlx::query(sql).execute(pool).await.unwrap();
    }
    assert_eq!(schema_version(pool).await, version);
    for (table, write) in PREVIOUS_WRITES {
        let key = key_of(table);
        let count = || async move {
            sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
                "SELECT COUNT(*) FROM {table}"
            )))
            .fetch_one(pool)
            .await
            .unwrap()
        };
        // In conflict with a row from before the rebuild: no second row
        sqlx::query(write).bind(BIG).execute(pool).await.unwrap();
        assert_eq!(count().await, 3, "{table}");
        // A new row, twice: one row
        sqlx::query(write)
            .bind(BIG + 5)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(write)
            .bind(BIG + 5)
            .execute(pool)
            .await
            .unwrap();
        assert_eq!(count().await, 4, "{table}");
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {key}, typeof({key}) FROM {table} WHERE {key} = ?"
        )))
        .bind(BIG + 5)
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(row.get::<i64, _>(0), BIG + 5, "{table}");
        assert_eq!(row.get::<String, _>(1), "integer", "{table}");
        // A key is still required and still unique
        let null = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET {key} = NULL WHERE {key} = ?"
        )))
        .bind(BIG + 5)
        .execute(pool)
        .await;
        assert!(null.is_err(), "{table} took a NULL key");
        let twice = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET {key} = 3 WHERE {key} = ?"
        )))
        .bind(BIG + 5)
        .execute(pool)
        .await;
        assert!(twice.is_err(), "{table} took a key twice");
        let deleted = sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM {table} WHERE {key} = ?"
        )))
        .bind(BIG + 5)
        .execute(pool)
        .await
        .unwrap();
        assert_eq!(deleted.rows_affected(), 1, "{table}");
    }
    assert_eq!(dump(pool).await.len(), rows_before.len());
}

/// After the rebuild each key takes a text id next to the numbers, read back as it went
/// in; before it, the row id refused one
#[tokio::test]
async fn a_rebuilt_key_takes_a_text_id_and_a_new_database_needs_no_rebuild() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".putiosync.db");
    let db = Database::new(&path).await.unwrap();
    let pool = db.pool();
    let version = schema_version(pool).await;
    for (table, _) in PREVIOUS {
        assert!(table_sql(pool, table)
            .await
            .contains("INT PRIMARY KEY NOT NULL"));
    }
    let text = RemoteId::text("rd", "ABC123").unwrap();
    let digits = RemoteId::text("rd", "0123").unwrap();
    for (table, write) in PREVIOUS_WRITES {
        let key = key_of(table);
        for id in [
            RemoteId::from(BIG),
            text.clone(),
            digits.clone(),
            text.clone(),
        ] {
            sqlx::query(write).bind(id).execute(pool).await.unwrap();
        }
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {key}, typeof({key}) FROM {table} ORDER BY {key}"
        )))
        .fetch_all(pool)
        .await
        .unwrap();
        let read: Vec<(RemoteId, String)> = rows
            .iter()
            .map(|r| (r.get::<RemoteId, _>(0), r.get::<String, _>(1)))
            .collect();
        // Numbers sort before text, and each id is stored as what it is
        assert_eq!(
            read,
            [
                (RemoteId::from(BIG), "integer".to_string()),
                (digits.clone(), "text".to_string()),
                (text.clone(), "text".to_string()),
            ],
            "{table}"
        );
        let found: Option<RemoteId> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT {key} FROM {table} WHERE {key} = ?"
        )))
        .bind(text.clone())
        .fetch_optional(pool)
        .await
        .unwrap();
        assert_eq!(found, Some(text.clone()), "{table}");
    }
    db.close().await.unwrap();
    let db = Database::new(&path).await.unwrap();
    assert_eq!(schema_version(db.pool()).await, version);

    // The previous declaration is why the rebuild is needed
    let old = SqlitePool::connect("sqlite::memory:").await.unwrap();
    sqlx::query(PREVIOUS[5].1).execute(&old).await.unwrap();
    let refused = sqlx::query(PREVIOUS_WRITES[5].1)
        .bind(text.clone())
        .execute(&old)
        .await;
    assert!(refused.is_err());
}

/// The id columns that are not keys: a number in and out as a number, a text as text
#[tokio::test]
async fn an_id_is_read_back_from_an_ordinary_id_column_as_it_was_bound() {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::new(dir.path().join(".putiosync.db"))
        .await
        .unwrap();
    let insert = "INSERT INTO download_queue (file_id, filename, file_size, download_url, status) \
                  VALUES (?, 'f.mkv', 1, '', 'pending')";
    let text = RemoteId::text("rd", "ABC123").unwrap();
    for id in [RemoteId::from(BIG), text.clone()] {
        sqlx::query(insert)
            .bind(id)
            .execute(db.pool())
            .await
            .unwrap();
    }
    let ids: Vec<RemoteId> = sqlx::query_scalar("SELECT file_id FROM download_queue ORDER BY id")
        .fetch_all(db.pool())
        .await
        .unwrap();
    assert_eq!(ids, [RemoteId::from(BIG), text]);
    // The row of the number is the row the repository has always found
    let row = db.queue().get_by_file_id(BIG).await.unwrap().unwrap();
    assert_eq!(row.file_id, BIG);
    // A text that is not an id is an error, not an id
    sqlx::query("UPDATE download_queue SET file_id = 'abc' WHERE file_id = 'rd:ABC123'")
        .execute(db.pool())
        .await
        .unwrap();
    let bad = sqlx::query_scalar::<_, RemoteId>("SELECT file_id FROM download_queue ORDER BY id")
        .fetch_all(db.pool())
        .await;
    assert!(bad.is_err());
}

/// A rebuild that cannot finish changes nothing: one transaction for all eight tables
#[tokio::test]
async fn a_rebuild_that_fails_leaves_every_table_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(".putiosync.db");
    previous(&path).await;
    let raw = SqlitePool::connect(&format!("sqlite://{}", path.display()))
        .await
        .unwrap();
    // The last table of the eight holds a column this version has no place for, and a
    // table left over from a rebuild that was cut short is in the way of the first
    sqlx::query("ALTER TABLE pipeline_deferred_deletes ADD COLUMN own TEXT")
        .execute(&raw)
        .await
        .unwrap();
    sqlx::query("CREATE TABLE download_sources_new (x)")
        .execute(&raw)
        .await
        .unwrap();
    let rows_before = dump(&raw).await;
    let extras_before = extras(&raw).await;
    raw.close().await;

    assert!(Database::new(&path).await.is_err());

    let raw = SqlitePool::connect(&format!("sqlite://{}", path.display()))
        .await
        .unwrap();
    for (table, _) in PREVIOUS {
        assert!(table_sql(&raw, table).await.contains("INTEGER PRIMARY KEY"));
    }
    assert_eq!(dump(&raw).await, rows_before);
    assert_eq!(extras(&raw).await, extras_before);

    // With the column gone the same database is rebuilt
    sqlx::query("ALTER TABLE pipeline_deferred_deletes DROP COLUMN own")
        .execute(&raw)
        .await
        .unwrap();
    raw.close().await;
    let db = Database::new(&path).await.unwrap();
    for (table, _) in PREVIOUS {
        assert!(table_sql(db.pool(), table)
            .await
            .contains("INT PRIMARY KEY NOT NULL"));
    }
    let leftover: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM sqlite_master WHERE name LIKE '%\\_new' ESCAPE '\\'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(leftover, 0);
}
