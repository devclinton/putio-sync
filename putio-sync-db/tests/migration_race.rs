//! Two processes open a database from an older version at the same time, as when a CLI
//! command runs while an upgraded daemon starts

use putio_sync_db::Database;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Barrier;

/// Columns later versions added
const ADDED: [(&str, &str); 4] = [
    ("download_queue", "relative_path"),
    ("download_queue", "save_as"),
    ("download_history", "outcome"),
    ("downloads", "verify"),
];

async fn old_database(path: &Path) {
    let db = Database::new(path).await.unwrap();
    for (table, column) in ADDED {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "ALTER TABLE {table} DROP COLUMN {column}"
        )))
        .execute(db.pool())
        .await
        .unwrap();
    }
    db.close().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_opens_at_once_both_upgrade_an_old_database() {
    for round in 0..40 {
        let dir = tempfile::tempdir().unwrap();
        let path: PathBuf = dir.path().join("old.db");
        old_database(&path).await;

        let start = Arc::new(Barrier::new(2));
        let opens = [(); 2].map(|_| {
            let (path, start) = (path.clone(), start.clone());
            tokio::spawn(async move {
                start.wait().await;
                Database::new(&path).await
            })
        });
        for open in opens {
            let db = match open.await.unwrap() {
                Ok(db) => db,
                Err(e) => panic!("round {round}: {e}"),
            };
            for (table, column) in ADDED {
                let (count,): (i64,) =
                    sqlx::query_as("SELECT COUNT(*) FROM pragma_table_info(?) WHERE name = ?")
                        .bind(table)
                        .bind(column)
                        .fetch_one(db.pool())
                        .await
                        .unwrap();
                assert_eq!(count, 1, "{table}.{column}");
            }
            db.close().await.unwrap();
        }
    }
}

/// Open `path` twice at once; both opens must succeed
async fn open_twice(path: &Path, round: usize) -> [Database; 2] {
    let start = Arc::new(Barrier::new(2));
    let opens = [(); 2].map(|_| {
        let (path, start) = (path.to_path_buf(), start.clone());
        tokio::spawn(async move {
            start.wait().await;
            Database::new(&path).await
        })
    });
    let mut dbs = Vec::new();
    for open in opens {
        match open.await.unwrap() {
            Ok(db) => dbs.push(db),
            Err(e) => panic!("round {round}: {e}"),
        }
    }
    dbs.try_into().ok().unwrap()
}

/// One plain connection to the file, outside the pool's settings
async fn raw(path: &Path) -> sqlx::SqliteConnection {
    use sqlx::Connection;
    sqlx::SqliteConnection::connect_with(&sqlx::sqlite::SqliteConnectOptions::new().filename(path))
        .await
        .unwrap()
}

/// A database from before WAL, or copied without its `-wal` file, uses a rollback journal
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_opens_at_once_both_switch_an_old_database_to_wal() {
    use sqlx::Connection;
    for round in 0..40 {
        let dir = tempfile::tempdir().unwrap();
        let path: PathBuf = dir.path().join("old.db");
        Database::new(&path).await.unwrap().close().await.unwrap();
        let mut conn = raw(&path).await;
        let (mode,): (String,) = sqlx::query_as("PRAGMA journal_mode = DELETE")
            .fetch_one(&mut conn)
            .await
            .unwrap();
        assert_eq!(mode, "delete");
        conn.close().await.unwrap();

        for db in open_twice(&path, round).await {
            let (mode,): (String,) = sqlx::query_as("PRAGMA journal_mode")
                .fetch_one(db.pool())
                .await
                .unwrap();
            assert_eq!(mode, "wal", "round {round}");
            db.close().await.unwrap();
        }
    }
}

/// `pipeline_steps` as it was before the subtitle and translation step kinds
const OLD_KINDS: &str = "CHECK (kind IN ('hook', 'download', 'notify'))";

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_opens_at_once_both_rebuild_an_old_pipeline_steps_table() {
    use sqlx::Connection;
    for round in 0..20 {
        let dir = tempfile::tempdir().unwrap();
        let path: PathBuf = dir.path().join("old.db");
        let db = Database::new(&path).await.unwrap();
        sqlx::query(
            "INSERT INTO pipeline_items (key, name, source, stage, state) \
             VALUES ('transfer:1', 'n', 'arr', 'post_processing', 'running')",
        )
        .execute(db.pool())
        .await
        .unwrap();
        for name in ["a", "b", "c"] {
            sqlx::query(
                "INSERT INTO pipeline_steps (item_key, stage, kind, name, state) \
                 VALUES ('transfer:1', 'post_processing', 'hook', ?, 'waiting')",
            )
            .bind(name)
            .execute(db.pool())
            .await
            .unwrap();
        }
        let (sql,): (String,) = sqlx::query_as(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'pipeline_steps'",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        db.close().await.unwrap();
        // Put the older kind list back: same columns, new table, copy, swap
        let kinds_start = sql.find("CHECK (kind IN").unwrap();
        let kinds_end = kinds_start + sql[kinds_start..].find("))").unwrap() + 2;
        let old = format!("{}{}{}", &sql[..kinds_start], OLD_KINDS, &sql[kinds_end..]).replacen(
            "pipeline_steps",
            "pipeline_steps_old",
            1,
        );
        let mut conn = raw(&path).await;
        for step in [
            old.as_str(),
            "INSERT INTO pipeline_steps_old SELECT * FROM pipeline_steps",
            "DROP TABLE pipeline_steps",
            "ALTER TABLE pipeline_steps_old RENAME TO pipeline_steps",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(step))
                .execute(&mut conn)
                .await
                .unwrap();
        }
        conn.close().await.unwrap();

        for db in open_twice(&path, round).await {
            let (sql,): (String,) = sqlx::query_as(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'pipeline_steps'",
            )
            .fetch_one(db.pool())
            .await
            .unwrap();
            assert!(sql.contains("'translate'"), "round {round}");
            let (rows,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM pipeline_steps")
                .fetch_one(db.pool())
                .await
                .unwrap();
            assert_eq!(rows, 3, "round {round}");
            db.close().await.unwrap();
        }
    }
}
