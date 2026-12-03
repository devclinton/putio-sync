//! Daily UI usage and error counts (feature 072).

use putio_sync_db::{Database, UsageKey};

fn key(kind: &str, name: &str) -> UsageKey {
    UsageKey {
        kind: kind.to_string(),
        name: name.to_string(),
        file: String::new(),
        line: 0,
        version: "1.0.0".to_string(),
    }
}

async fn open() -> (tempfile::TempDir, Database) {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::new(dir.path().join(".putiosync.db"))
        .await
        .unwrap();
    (dir, db)
}

#[tokio::test]
async fn add_sums_and_totals_window() {
    let (_dir, db) = open().await;
    let repo = db.ui_usage();
    let k = key("page", "status");
    repo.add("2026-12-01", &k, 2).await.unwrap();
    repo.add("2026-12-02", &k, 3).await.unwrap();
    repo.add("2026-12-02", &k, 0).await.unwrap();

    let since_2 = repo.totals_since("2026-12-02").await.unwrap();
    assert_eq!(since_2, vec![(k.clone(), 3)]);
    let since_1 = repo.totals_since("2026-12-01").await.unwrap();
    assert_eq!(since_1, vec![(k, 5)]);
}

#[tokio::test]
async fn error_rows_keep_file_and_line_apart() {
    let (_dir, db) = open().await;
    let repo = db.ui_usage();
    let mut a = key("uncaught", "TypeError");
    a.file = "app.js".into();
    a.line = 10;
    let mut b = a.clone();
    b.line = 11;
    repo.add("2026-12-01", &a, 1).await.unwrap();
    repo.add("2026-12-01", &b, 4).await.unwrap();
    let mut totals = repo.totals_since("2026-12-01").await.unwrap();
    totals.sort_by_key(|(k, _)| k.line);
    assert_eq!(totals, vec![(a, 1), (b, 4)]);
}

#[tokio::test]
async fn prune_and_clear() {
    let (_dir, db) = open().await;
    let repo = db.ui_usage();
    let k = key("feature", "palette_open");
    repo.add("2026-12-01", &k, 1).await.unwrap();
    repo.add("2026-12-02", &k, 1).await.unwrap();

    repo.prune_before("2026-12-02").await.unwrap();
    assert_eq!(repo.totals_since("0000-00-00").await.unwrap(), vec![(k, 1)]);

    repo.clear().await.unwrap();
    assert!(repo.totals_since("0000-00-00").await.unwrap().is_empty());
}
