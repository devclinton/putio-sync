//! Queue repository for managing download queue

use super::error::{tracked, DbResult};
use super::models::{QueueItem, QueueStatus};
use putio_sync_client::RemoteId;
use putio_sync_telemetry::DbOp;
use sqlx::SqlitePool;
use tracing::debug;

/// Repository for queue operations
pub struct QueueRepository<'a> {
    pool: &'a SqlitePool,
}

impl<'a> QueueRepository<'a> {
    /// Create a new queue repository
    pub fn new(pool: &'a SqlitePool) -> Self {
        Self { pool }
    }

    /// Add an item to the queue with its initial status (`pending`, or `paused` when its
    /// transfer is on hold). An existing row keeps its status.
    #[allow(clippy::too_many_arguments)]
    pub async fn add(
        &self,
        file_id: impl Into<RemoteId>,
        filename: &str,
        file_size: i64,
        download_url: &str,
        relative_path: &str,
        priority: i64,
        status: QueueStatus,
    ) -> DbResult<i64> {
        let file_id: RemoteId = file_id.into();
        self.add_with_path_kept(
            file_id,
            filename,
            file_size,
            download_url,
            relative_path,
            priority,
            status,
            false,
        )
        .await
    }

    /// [`Self::add`], marking the row `fixed_path` when asked: such a file is
    /// overwritten rather than saved under a numbered name. Once set, a later add
    /// without it keeps it.
    #[allow(clippy::too_many_arguments)]
    pub async fn add_with_path_kept(
        &self,
        file_id: impl Into<RemoteId>,
        filename: &str,
        file_size: i64,
        download_url: &str,
        relative_path: &str,
        priority: i64,
        status: QueueStatus,
        fixed_path: bool,
    ) -> DbResult<i64> {
        let file_id: RemoteId = file_id.into();
        debug!(
            "Adding to queue: file_id={}, filename={}, size={}, relative_path={}, priority={}",
            file_id, filename, file_size, relative_path, priority
        );

        let result = sqlx::query(
            r#"
            INSERT INTO download_queue (file_id, filename, file_size, download_url, relative_path, priority, status, fixed_path)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(file_id) DO UPDATE SET
                priority = excluded.priority,
                relative_path = excluded.relative_path,
                fixed_path = MAX(fixed_path, excluded.fixed_path),
                updated_at = CURRENT_TIMESTAMP
            "#,
        )
        .bind(&file_id)
        .bind(filename)
        .bind(file_size)
        .bind(download_url)
        .bind(relative_path)
        .bind(priority)
        .bind(status.to_string())
        .bind(fixed_path)
        .execute(self.pool)
        .await
        .map_err(tracked(DbOp::Queue, "Failed to add to queue"))?;

        Ok(result.last_insert_rowid())
    }

    /// Remember the numbered name a "keep both" download writes to, so a restart
    /// resumes the same file; `None` clears it
    pub async fn set_save_as(
        &self,
        file_id: impl Into<RemoteId>,
        save_as: Option<&str>,
    ) -> DbResult<()> {
        let file_id: RemoteId = file_id.into();
        sqlx::query("UPDATE download_queue SET save_as = ? WHERE file_id = ?")
            .bind(save_as)
            .bind(&file_id)
            .execute(self.pool)
            .await
            .map_err(tracked(DbOp::Queue, "Failed to set queue save_as"))?;
        Ok(())
    }

    /// Queue a file to be downloaded over whatever is at its path after a verify run
    /// found it bad (feature 034). An existing row is set back to `pending`, keeps its
    /// place and gets the flag; `save_as` is the name it was saved under when that
    /// differs from Put.io's.
    #[allow(clippy::too_many_arguments)]
    pub async fn add_redownload(
        &self,
        file_id: impl Into<RemoteId>,
        filename: &str,
        file_size: i64,
        download_url: &str,
        relative_path: &str,
        save_as: Option<&str>,
    ) -> DbResult<i64> {
        let file_id: RemoteId = file_id.into();
        let result = sqlx::query(
            r#"
            INSERT INTO download_queue (file_id, filename, file_size, download_url, relative_path, priority, status, save_as, redownload)
            VALUES (?, ?, ?, ?, ?, 0, 'pending', ?, 1)
            ON CONFLICT(file_id) DO UPDATE SET
                status = 'pending',
                relative_path = excluded.relative_path,
                save_as = excluded.save_as,
                redownload = 1,
                updated_at = CURRENT_TIMESTAMP
            "#,
        )
        .bind(&file_id)
        .bind(filename)
        .bind(file_size)
        .bind(download_url)
        .bind(relative_path)
        .bind(save_as)
        .execute(self.pool)
        .await
        .map_err(tracked(DbOp::Queue, "Failed to queue a re-download"))?;
        Ok(result.last_insert_rowid())
    }

    /// Get all pending items ordered by priority (highest first)
    pub async fn get_pending(&self) -> DbResult<Vec<QueueItem>> {
        let items = sqlx::query_as::<_, QueueItem>(
            r#"
            SELECT * FROM download_queue
            WHERE status = 'pending'
            ORDER BY priority DESC, created_at ASC
            "#,
        )
        .fetch_all(self.pool)
        .await
        .map_err(tracked(DbOp::Queue, "Failed to get pending queue items"))?;

        Ok(items)
    }

    /// Atomically claim the next pending item by updating its status to downloading
    ///
    /// This prevents race conditions where multiple workers try to process the same item.
    /// Returns None if no pending items are available.
    pub async fn claim_next_pending(&self) -> DbResult<Option<QueueItem>> {
        self.claim_next_pending_fitting(i64::MAX).await
    }

    /// [`claim_next_pending`](Self::claim_next_pending), skipping rows bigger than `max_size`
    ///
    /// Takes the first pending row, in the usual priority order, whose `file_size` is at
    /// most `max_size`. A row of unknown size (0 or less) always fits. A big row at the
    /// head is left untouched (status and `updated_at` unchanged), so smaller rows behind
    /// it still run.
    pub async fn claim_next_pending_fitting(&self, max_size: i64) -> DbResult<Option<QueueItem>> {
        // A single write statement takes the write lock up front. A deferred transaction
        // (SELECT then UPDATE) fails with SQLITE_BUSY when two workers upgrade at once,
        // because SQLite skips the busy handler for read-to-write upgrades.
        sqlx::query_as::<_, QueueItem>(
            r#"
            UPDATE download_queue
            SET status = 'downloading', updated_at = CURRENT_TIMESTAMP,
                -- A new token for each claim; never 0, which means unclaimed
                claim = (SELECT CASE WHEN r = 0 THEN 1 ELSE r END FROM (SELECT random() AS r))
            WHERE file_id = (
                SELECT file_id FROM download_queue
                WHERE status = 'pending' AND file_size <= ?
                ORDER BY priority DESC, created_at ASC
                LIMIT 1
            )
            AND status = 'pending'
            RETURNING *
            "#,
        )
        .bind(max_size)
        .fetch_optional(self.pool)
        .await
        .map_err(tracked(DbOp::Queue, "Failed to claim queue item"))
    }

    /// Put rows left in `downloading` back to `pending`
    ///
    /// Only `pending` rows are claimed, so a row a crash left in `downloading` would
    /// otherwise never run again. Call once at startup, before any worker starts; it
    /// keeps priority and `created_at`, so queue order is unchanged. Returns the count.
    pub async fn requeue_interrupted(&self) -> DbResult<usize> {
        let result = sqlx::query(
            r#"
            UPDATE download_queue
            SET status = 'pending', updated_at = CURRENT_TIMESTAMP
            WHERE status = 'downloading'
            "#,
        )
        .execute(self.pool)
        .await
        .map_err(tracked(
            DbOp::Queue,
            "Failed to requeue interrupted downloads",
        ))?;

        Ok(result.rows_affected() as usize)
    }

    /// Get all queue items
    pub async fn get_all(&self) -> DbResult<Vec<QueueItem>> {
        let items = sqlx::query_as::<_, QueueItem>(
            r#"
            SELECT * FROM download_queue
            ORDER BY priority DESC, created_at ASC
            "#,
        )
        .fetch_all(self.pool)
        .await
        .map_err(tracked(DbOp::Queue, "Failed to get queue items"))?;

        Ok(items)
    }

    /// The rows being downloaded now, in queue order
    pub async fn get_downloading(&self) -> DbResult<Vec<QueueItem>> {
        sqlx::query_as::<_, QueueItem>(
            r#"
            SELECT * FROM download_queue
            WHERE status = 'downloading'
            ORDER BY priority DESC, created_at ASC
            "#,
        )
        .fetch_all(self.pool)
        .await
        .map_err(tracked(
            DbOp::Queue,
            "Failed to get downloading queue items",
        ))
    }

    /// `(file_id, status)` of every queue row: one read for a pass that would otherwise
    /// look each file up on its own
    pub async fn statuses(&self) -> DbResult<Vec<(RemoteId, String)>> {
        sqlx::query_as::<_, (RemoteId, String)>("SELECT file_id, status FROM download_queue")
            .fetch_all(self.pool)
            .await
            .map_err(tracked(DbOp::Queue, "Failed to read queue statuses"))
    }

    /// The queue rows of one Put.io transfer, through `download_sources`, in queue order
    /// (feature 039, FR-023)
    pub async fn get_for_transfer(
        &self,
        transfer_id: impl Into<RemoteId>,
    ) -> DbResult<Vec<QueueItem>> {
        let transfer_id: RemoteId = transfer_id.into();
        sqlx::query_as::<_, QueueItem>(
            r#"
            SELECT q.* FROM download_queue q
            JOIN download_sources s ON s.file_id = q.file_id
            WHERE s.transfer_id = ?
            ORDER BY q.priority DESC, q.created_at ASC
            "#,
        )
        .bind(&transfer_id)
        .fetch_all(self.pool)
        .await
        .map_err(tracked(
            DbOp::Queue,
            "Failed to get queue items of a transfer",
        ))
    }

    /// The queue rows written into `relative_path` that belong to no transfer, in queue
    /// order: the files of an Active page `folder:` row
    pub async fn get_for_folder(&self, relative_path: &str) -> DbResult<Vec<QueueItem>> {
        sqlx::query_as::<_, QueueItem>(
            r#"
            SELECT q.* FROM download_queue q
            LEFT JOIN download_sources s ON s.file_id = q.file_id
            WHERE q.relative_path = ? AND s.transfer_id IS NULL
            ORDER BY q.priority DESC, q.created_at ASC
            "#,
        )
        .bind(relative_path)
        .fetch_all(self.pool)
        .await
        .map_err(tracked(
            DbOp::Queue,
            "Failed to get queue items of a folder",
        ))
    }

    /// Get a queue item by file_id
    pub async fn get_by_file_id(
        &self,
        file_id: impl Into<RemoteId>,
    ) -> DbResult<Option<QueueItem>> {
        let file_id: RemoteId = file_id.into();
        let item = sqlx::query_as::<_, QueueItem>(
            r#"
            SELECT * FROM download_queue
            WHERE file_id = ?
            "#,
        )
        .bind(&file_id)
        .fetch_optional(self.pool)
        .await
        .map_err(tracked(DbOp::Queue, "Failed to get queue item by file_id"))?;

        Ok(item)
    }

    /// Update queue item status
    pub async fn update_status(
        &self,
        file_id: impl Into<RemoteId>,
        status: QueueStatus,
    ) -> DbResult<()> {
        let file_id: RemoteId = file_id.into();
        sqlx::query(
            r#"
            UPDATE download_queue
            SET status = ?, updated_at = CURRENT_TIMESTAMP
            WHERE file_id = ?
            "#,
        )
        .bind(status.to_string())
        .bind(&file_id)
        .execute(self.pool)
        .await
        .map_err(tracked(DbOp::Queue, "Failed to update queue status"))?;

        Ok(())
    }

    /// Update queue item priority
    pub async fn update_priority(
        &self,
        file_id: impl Into<RemoteId>,
        priority: i64,
    ) -> DbResult<()> {
        let file_id: RemoteId = file_id.into();
        sqlx::query(
            r#"
            UPDATE download_queue
            SET priority = ?, updated_at = CURRENT_TIMESTAMP
            WHERE file_id = ?
            "#,
        )
        .bind(priority)
        .bind(&file_id)
        .execute(self.pool)
        .await
        .map_err(tracked(DbOp::Queue, "Failed to update queue priority"))?;

        Ok(())
    }

    /// Give the rows in `file_ids` strictly decreasing priorities, so `get_all` and the
    /// workers list them in that order (first = highest priority). One transaction.
    pub async fn set_order(&self, file_ids: &[RemoteId]) -> DbResult<()> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(tracked(DbOp::Queue, "Failed to reorder queue"))?;
        let top = file_ids.len() as i64;
        for (index, file_id) in file_ids.iter().enumerate() {
            sqlx::query(
                r#"
                UPDATE download_queue
                SET priority = ?, updated_at = CURRENT_TIMESTAMP
                WHERE file_id = ?
                "#,
            )
            .bind(top - index as i64)
            .bind(file_id)
            .execute(&mut *tx)
            .await
            .map_err(tracked(DbOp::Queue, "Failed to reorder queue"))?;
        }
        tx.commit()
            .await
            .map_err(tracked(DbOp::Queue, "Failed to reorder queue"))
    }

    /// Pause the `pending` or `downloading` rows among `file_ids` (feature 039). Returns
    /// the ids it changed; the caller stops the running ones.
    pub async fn pause_files(&self, file_ids: &[RemoteId]) -> DbResult<Vec<RemoteId>> {
        self.set_status_where(
            file_ids,
            QueueStatus::Paused,
            "status IN ('pending', 'downloading')",
            "Failed to pause queue items",
        )
        .await
    }

    /// Pause the `pending` rows among `file_ids`, leaving running ones alone: for a caller
    /// in another process than the downloads, which cannot stop them (the CLI). Returns the
    /// ids it changed.
    pub async fn pause_pending(&self, file_ids: &[RemoteId]) -> DbResult<Vec<RemoteId>> {
        self.set_status_where(
            file_ids,
            QueueStatus::Paused,
            "status = 'pending'",
            "Failed to pause queue items",
        )
        .await
    }

    /// Put the `paused` rows among `file_ids` back to `pending`. Priority and row id are
    /// kept, so queue order is unchanged. Returns the ids it changed.
    pub async fn resume_files(&self, file_ids: &[RemoteId]) -> DbResult<Vec<RemoteId>> {
        self.set_status_where(
            file_ids,
            QueueStatus::Pending,
            "status = 'paused'",
            "Failed to resume queue items",
        )
        .await
    }

    /// Put the `failed` rows among `file_ids` back to `pending`, keeping queue order.
    /// Returns the ids it changed.
    pub async fn retry_files(&self, file_ids: &[RemoteId]) -> DbResult<Vec<RemoteId>> {
        self.set_status_where(
            file_ids,
            QueueStatus::Pending,
            "status = 'failed'",
            "Failed to retry queue items",
        )
        .await
    }

    /// Mark `file_id` failed if its row is still `downloading` under `claim`, the token
    /// [`claim_next_pending_fitting`](Self::claim_next_pending_fitting) returned to the
    /// worker reporting the failure. A row paused, queued again, removed or claimed again
    /// by another worker since is left alone. Returns whether the row changed.
    pub async fn fail_claimed(&self, file_id: impl Into<RemoteId>, claim: i64) -> DbResult<bool> {
        let file_id: RemoteId = file_id.into();
        let changed = sqlx::query(
            "UPDATE download_queue SET status = 'failed', updated_at = CURRENT_TIMESTAMP \
             WHERE file_id = ? AND status = 'downloading' AND claim = ?",
        )
        .bind(&file_id)
        .bind(claim)
        .execute(self.pool)
        .await
        .map_err(tracked(DbOp::Queue, "Failed to update queue status"))?;
        Ok(changed.rows_affected() > 0)
    }

    /// Take `file_id` out of the queue after its download finished, if its row still
    /// carries `claim`, the token the finishing worker was given (plan 71). The row's
    /// status does not matter: a pause or a stop of the queue that came as the download
    /// finished changes nothing, the file is there. A row removed and queued again, or
    /// claimed again by another worker, has another token and stays. Returns whether a
    /// row was removed.
    pub async fn complete_claimed(
        &self,
        file_id: impl Into<RemoteId>,
        claim: i64,
    ) -> DbResult<bool> {
        let file_id: RemoteId = file_id.into();
        let removed = sqlx::query("DELETE FROM download_queue WHERE file_id = ? AND claim = ?")
            .bind(&file_id)
            .bind(claim)
            .execute(self.pool)
            .await
            .map_err(tracked(DbOp::Queue, "Failed to remove from queue"))?;
        Ok(removed.rows_affected() > 0)
    }

    /// Put the `downloading` rows among `file_ids` back to `pending`: the Pause local
    /// downloads switch stops them without pausing them. Returns the ids it changed.
    pub async fn unclaim_files(&self, file_ids: &[RemoteId]) -> DbResult<Vec<RemoteId>> {
        self.set_status_where(
            file_ids,
            QueueStatus::Pending,
            "status = 'downloading'",
            "Failed to requeue running queue items",
        )
        .await
    }

    /// Set `status` on the rows among `file_ids` that match `condition`, returning their ids
    async fn set_status_where(
        &self,
        file_ids: &[RemoteId],
        status: QueueStatus,
        condition: &str,
        context: &'static str,
    ) -> DbResult<Vec<RemoteId>> {
        if file_ids.is_empty() {
            return Ok(Vec::new());
        }
        let placeholders = vec!["?"; file_ids.len()].join(", ");
        let sql = format!(
            "UPDATE download_queue SET status = ?, updated_at = CURRENT_TIMESTAMP \
             WHERE file_id IN ({placeholders}) AND {condition} RETURNING file_id"
        );
        let mut query = sqlx::query_scalar::<_, RemoteId>(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(status.to_string());
        for id in file_ids {
            query = query.bind(id);
        }
        query
            .fetch_all(self.pool)
            .await
            .map_err(tracked(DbOp::Queue, context))
    }

    /// Failed rows, oldest first (doctor, feature 010)
    pub async fn failed(&self) -> DbResult<Vec<QueueItem>> {
        sqlx::query_as::<_, QueueItem>(
            "SELECT * FROM download_queue WHERE status = 'failed' ORDER BY updated_at ASC",
        )
        .fetch_all(self.pool)
        .await
        .map_err(tracked(DbOp::Queue, "Failed to list failed queue items"))
    }

    /// Rows a download still owns: pending, downloading or paused (doctor, feature 010)
    pub async fn claimed(&self) -> DbResult<Vec<QueueItem>> {
        sqlx::query_as::<_, QueueItem>(
            r#"
            SELECT * FROM download_queue
            WHERE status IN ('pending', 'downloading', 'paused')
            ORDER BY priority DESC, created_at ASC
            "#,
        )
        .fetch_all(self.pool)
        .await
        .map_err(tracked(DbOp::Queue, "Failed to list claimed queue items"))
    }

    /// Remove item from queue
    pub async fn remove(&self, file_id: impl Into<RemoteId>) -> DbResult<()> {
        let file_id: RemoteId = file_id.into();
        sqlx::query(
            r#"
            DELETE FROM download_queue
            WHERE file_id = ?
            "#,
        )
        .bind(&file_id)
        .execute(self.pool)
        .await
        .map_err(tracked(DbOp::Queue, "Failed to remove from queue"))?;

        Ok(())
    }

    /// Clear completed items from queue
    pub async fn clear_completed(&self) -> DbResult<usize> {
        let result = sqlx::query(
            r#"
            DELETE FROM download_queue
            WHERE status = 'completed'
            "#,
        )
        .execute(self.pool)
        .await
        .map_err(tracked(DbOp::Queue, "Failed to clear completed items"))?;

        Ok(result.rows_affected() as usize)
    }

    /// Delete completed rows not touched for `keep_days` days. A finished download is
    /// removed from the queue at once and kept in `downloads`; a completed row only
    /// survives from an older version or a failed removal, and nothing reads it.
    pub async fn prune_completed(&self, keep_days: i64) -> DbResult<u64> {
        let result = sqlx::query(
            "DELETE FROM download_queue WHERE status = 'completed' AND updated_at < datetime('now', ?)",
        )
        .bind(format!("-{keep_days} days"))
        .execute(self.pool)
        .await
        .map_err(tracked(DbOp::Queue, "Failed to prune completed queue rows"))?;
        Ok(result.rows_affected())
    }

    /// Row counts for the states that have a queue gauge
    pub async fn counts_by_status(&self) -> DbResult<Vec<(String, i64)>> {
        sqlx::query_as::<_, (String, i64)>(
            r#"
            SELECT status, COUNT(*) FROM download_queue
            WHERE status IN ('pending', 'downloading', 'paused', 'failed')
            GROUP BY status
            "#,
        )
        .fetch_all(self.pool)
        .await
        .map_err(tracked(DbOp::Queue, "Failed to count queue items"))
    }

    /// Get queue statistics
    pub async fn get_stats(&self) -> DbResult<QueueStats> {
        let stats = sqlx::query_as::<_, QueueStats>(
            r#"
            SELECT
                COUNT(*) as total,
                SUM(CASE WHEN status = 'pending' THEN 1 ELSE 0 END) as pending,
                SUM(CASE WHEN status = 'downloading' THEN 1 ELSE 0 END) as downloading,
                SUM(CASE WHEN status = 'paused' THEN 1 ELSE 0 END) as paused,
                SUM(CASE WHEN status = 'completed' THEN 1 ELSE 0 END) as completed,
                SUM(CASE WHEN status = 'failed' THEN 1 ELSE 0 END) as failed
            FROM download_queue
            "#,
        )
        .fetch_one(self.pool)
        .await
        .map_err(tracked(DbOp::Queue, "Failed to get queue stats"))?;

        Ok(stats)
    }
}

/// Queue statistics
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct QueueStats {
    /// Total number of items in queue
    pub total: i64,
    /// Number of pending items
    pub pending: i64,
    /// Number of downloading items
    pub downloading: i64,
    /// Number of paused items
    pub paused: i64,
    /// Number of completed items
    pub completed: i64,
    /// Number of failed items
    pub failed: i64,
}
