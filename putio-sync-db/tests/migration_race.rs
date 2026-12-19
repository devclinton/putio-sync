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
