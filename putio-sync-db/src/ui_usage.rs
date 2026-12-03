//! UI usage and error counts (feature 072): per-day counts of the pages, settings sections
//! and features the web UI reported, and of the errors it hit. Days are `YYYY-MM-DD` in UTC.

use super::error::{tracked, DbResult};
use putio_sync_telemetry::DbOp;
use sqlx::{Row, SqlitePool};

/// What a count is for. Usage rows have an empty `file` and a `line` of 0.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct UsageKey {
    /// `page`, `section`, `feature` or an error kind
    pub kind: String,
    /// The page, section, feature or error name
    pub name: String,
    /// The script an error came from; empty for usage
    pub file: String,
    /// The line an error came from; 0 for usage
    pub line: u32,
    /// The app version that reported it
    pub version: String,
}

/// Repository for `ui_usage`
pub struct UiUsageRepository<'a> {
    pool: &'a SqlitePool,
}

impl<'a> UiUsageRepository<'a> {
    /// Create a new UI usage repository
    pub fn new(pool: &'a SqlitePool) -> Self {
        Self { pool }
    }

    /// Add `n` to the count for `key` on `day`
    pub async fn add(&self, day: &str, key: &UsageKey, n: u64) -> DbResult<()> {
        sqlx::query(
            "INSERT INTO ui_usage (day, kind, name, file, line, version, count)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (day, kind, name, file, line, version)
             DO UPDATE SET count = count + excluded.count",
        )
        .bind(day)
        .bind(&key.kind)
        .bind(&key.name)
        .bind(&key.file)
        .bind(i64::from(key.line))
        .bind(&key.version)
        .bind(i64::try_from(n).unwrap_or(i64::MAX))
        .execute(self.pool)
        .await
        .map_err(tracked(DbOp::Other, "Failed to record UI usage"))?;
        Ok(())
    }

    /// Counts per key, summed over the days `>= day`
    pub async fn totals_since(&self, day: &str) -> DbResult<Vec<(UsageKey, u64)>> {
        let rows = sqlx::query(
            "SELECT kind, name, file, line, version, SUM(count) AS total
             FROM ui_usage WHERE day >= ?
             GROUP BY kind, name, file, line, version
             ORDER BY kind, name, file, line, version",
        )
        .bind(day)
        .fetch_all(self.pool)
        .await
        .map_err(tracked(DbOp::Other, "Failed to read UI usage"))?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let key = UsageKey {
                    kind: row.get("kind"),
                    name: row.get("name"),
                    file: row.get("file"),
                    line: u32::try_from(row.get::<i64, _>("line")).unwrap_or(0),
                    version: row.get("version"),
                };
                let total: i64 = row.get("total");
                (key, u64::try_from(total).unwrap_or(0))
            })
            .collect())
    }

    /// Delete the counts of days before `day`
    pub async fn prune_before(&self, day: &str) -> DbResult<()> {
        sqlx::query("DELETE FROM ui_usage WHERE day < ?")
            .bind(day)
            .execute(self.pool)
            .await
            .map_err(tracked(DbOp::Other, "Failed to prune UI usage"))?;
        Ok(())
    }

    /// Delete every count
    pub async fn clear(&self) -> DbResult<()> {
        sqlx::query("DELETE FROM ui_usage")
            .execute(self.pool)
            .await
            .map_err(tracked(DbOp::Other, "Failed to clear UI usage"))?;
        Ok(())
    }
}
