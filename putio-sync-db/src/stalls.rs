//! The stalled-transfer record (feature 074): one row per transfer the stall tracker
//! watches, so a stall's age, the re-adds done and Keep waiting survive a restart

use super::error::{tracked, DbResult};
use putio_sync_client::RemoteId;
use putio_sync_telemetry::DbOp;
use sqlx::{Row, SqlitePool};

/// One row of `transfer_stalls`. Times are Unix seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StallRow {
    /// The provider's transfer id
    pub transfer_id: RemoteId,
    /// The torrent's info hash from its magnet, lower case
    pub hash: Option<String>,
    /// Bytes at `changed_at`
    pub downloaded: i64,
    /// When the bytes last moved: the stall's start
    pub changed_at: i64,
    /// Past the stall threshold
    pub stalled: bool,
    /// `availability:NN`, `no_peers` or `no_progress`, while stalled
    pub reason: Option<String>,
    /// Re-adds already done for this torrent
    pub readds: u32,
    /// The user exempted this transfer from the policy
    pub keep_waiting: bool,
    /// The policy action taken for this stall
    pub action: Option<String>,
    /// When `action` ran
    pub acted_at: Option<i64>,
}

fn stall_row(row: &sqlx::sqlite::SqliteRow) -> StallRow {
    StallRow {
        transfer_id: row.get("transfer_id"),
        hash: row.get("hash"),
        downloaded: row.get("downloaded"),
        changed_at: row.get("changed_at"),
        stalled: row.get("stalled"),
        reason: row.get("reason"),
        readds: row.get::<i64, _>("readds").clamp(0, u32::MAX as i64) as u32,
        keep_waiting: row.get("keep_waiting"),
        action: row.get("action"),
        acted_at: row.get("acted_at"),
    }
}

/// Repository for `transfer_stalls`
pub struct StallsRepository<'a> {
    pool: &'a SqlitePool,
}

impl<'a> StallsRepository<'a> {
    /// Create a new stalls repository
    pub fn new(pool: &'a SqlitePool) -> Self {
        Self { pool }
    }

    /// Every row
    pub async fn all(&self) -> DbResult<Vec<StallRow>> {
        let rows = sqlx::query(
            "SELECT transfer_id, hash, downloaded, changed_at, stalled, reason, readds, \
             keep_waiting, action, acted_at FROM transfer_stalls",
        )
        .fetch_all(self.pool)
        .await
        .map_err(tracked(DbOp::Other, "Failed to read stalled transfers"))?;
        Ok(rows.iter().map(stall_row).collect())
    }

    /// The row of a torrent by its info hash, so a re-added transfer (a new id) keeps
    /// the re-adds already done. The most re-added one when several have that hash.
    pub async fn by_hash(&self, hash: &str) -> DbResult<Option<StallRow>> {
        let row = sqlx::query(
            "SELECT transfer_id, hash, downloaded, changed_at, stalled, reason, readds, \
             keep_waiting, action, acted_at FROM transfer_stalls \
             WHERE hash = ? ORDER BY readds DESC LIMIT 1",
        )
        .bind(hash.to_ascii_lowercase())
        .fetch_optional(self.pool)
        .await
        .map_err(tracked(DbOp::Other, "Failed to read stalled transfer"))?;
        Ok(row.as_ref().map(stall_row))
    }

    /// Save (or replace) one row
    pub async fn upsert(&self, row: &StallRow) -> DbResult<()> {
        sqlx::query(
            r#"
            INSERT INTO transfer_stalls (transfer_id, hash, downloaded, changed_at, stalled,
                reason, readds, keep_waiting, action, acted_at)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(transfer_id) DO UPDATE SET
                hash = excluded.hash,
                downloaded = excluded.downloaded,
                changed_at = excluded.changed_at,
                stalled = excluded.stalled,
                reason = excluded.reason,
                readds = excluded.readds,
                keep_waiting = excluded.keep_waiting,
                action = excluded.action,
                acted_at = excluded.acted_at
            "#,
        )
        .bind(&row.transfer_id)
        .bind(&row.hash)
        .bind(row.downloaded)
        .bind(row.changed_at)
        .bind(row.stalled)
        .bind(&row.reason)
        .bind(row.readds as i64)
        .bind(row.keep_waiting)
        .bind(&row.action)
        .bind(row.acted_at)
        .execute(self.pool)
        .await
        .map_err(tracked(DbOp::Other, "Failed to save stalled transfer"))?;
        Ok(())
    }

    /// Forget one transfer: it finished, left the list or stopped downloading
    pub async fn delete(&self, id: &RemoteId) -> DbResult<()> {
        sqlx::query("DELETE FROM transfer_stalls WHERE transfer_id = ?")
            .bind(id)
            .execute(self.pool)
            .await
            .map_err(tracked(DbOp::Other, "Failed to delete stalled transfer"))?;
        Ok(())
    }

    /// Set or clear Keep waiting. `false` when no row has that id.
    pub async fn set_keep_waiting(&self, id: &RemoteId, keep_waiting: bool) -> DbResult<bool> {
        let done = sqlx::query("UPDATE transfer_stalls SET keep_waiting = ? WHERE transfer_id = ?")
            .bind(keep_waiting)
            .bind(id)
            .execute(self.pool)
            .await
            .map_err(tracked(DbOp::Other, "Failed to set Keep waiting"))?;
        Ok(done.rows_affected() > 0)
    }

    /// Record the policy action taken for a transfer's stall
    pub async fn record_action(&self, id: &RemoteId, action: &str, at: i64) -> DbResult<()> {
        sqlx::query("UPDATE transfer_stalls SET action = ?, acted_at = ? WHERE transfer_id = ?")
            .bind(action)
            .bind(at)
            .bind(id)
            .execute(self.pool)
            .await
            .map_err(tracked(
                DbOp::Other,
                "Failed to record stalled transfer action",
            ))?;
        Ok(())
    }
}
