//! # putio-sync-db
//!
//! SQLite database layer for putio-sync state management.
//!
//! This crate provides repository patterns for managing persistent state
//! including download tracking, history, statistics, and queue management.
//!
//! ## Features
//!
//! - **Download Tracking**: Track active downloads with progress and metadata
//! - **History Management**: Record download and delete operations
//! - **Statistics**: Aggregate statistics by date range and file extension
//! - **Queue Management**: Priority-based download queue
//! - **Torrent Tracking**: Checksum-based deduplication for processed torrents
//!
//! ## Usage
//!
//! ```no_run
//! use putio_sync_db::{Database, HistoryRepository};
//! use std::path::Path;
//!
//! #[tokio::main]
//! async fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let db = Database::new(Path::new("sync.db")).await?;
//!     let history = HistoryRepository::new(db.pool());
//!
//!     // Query history
//!     let entries = history.query(None, 10, 0, Some("ubuntu")).await?;
//!     Ok(())
//! }
//! ```

pub mod analytics;
pub mod arr;
pub mod choices;
pub mod decisions;
pub mod downloads;
pub mod error;
pub mod held;
pub mod history;
pub mod maintenance;
pub mod models;
pub mod organise_moves;
pub mod pipeline;
pub mod provider_torrents;
pub mod queue;
pub mod releases;
pub mod schema;
pub mod sources;
pub mod stalls;
pub mod stats;
pub mod storage;
pub mod stream_files;
pub mod torrents;
pub mod ui_usage;
pub mod updates;
pub mod verify;
pub mod whats_new;

pub use arr::{ArrItem, ArrRepository, ArrState, BlocklistState, NewArrItem, PutioProgress};
pub use choices::{Choice, ChoicesRepository};
pub use decisions::{RuleDecisionRecord, RuleDecisionsRepository};
pub use downloads::DownloadRepository;
pub use error::{DbError, DbResult};
pub use held::{Held, HeldRepository, HoldStats, NewHeld};
pub use history::{DailyTotals, HistoryRepository};
pub use organise_moves::{MoveStatus, NewMove, OrganiseMove, OrganiseMovesRepository};
pub use pipeline::{
    DeferredDelete, DeferredDeletesRepository, FinishedRepository, FlagsRepository, HoldsRepository,
};
pub use provider_torrents::DbLedger;
pub use queue::{QueueRepository, QueueStats};
pub use releases::{
    CheckState, FlagUndo, HeldSettle, NewCheck, NewReport, PendingCheck, ReleaseStats,
    ReleasesRepository, ReportKind, ReportRow,
};
pub use sources::SourcesRepository;
pub use stalls::{StallRow, StallsRepository};
pub use stats::{ExtensionStats, StatsRepository};
pub use storage::{NewRunFile, StorageRepository, StorageRun, StorageRunFile, UsageSample};
pub use stream_files::{StreamFile, StreamFilesRepository};
pub use torrents::ProcessedTorrentsRepository;
pub use ui_usage::{UiUsageRepository, UsageKey};
pub use updates::{UpdateState, UpdatesRepository};
pub use verify::{NewProblem, RunCounts, VerifyProblem, VerifyRepository, VerifyRun};
pub use whats_new::WhatsNewRepository;

use crate::error::tracked;
use putio_sync_client::RemoteId;
use putio_sync_telemetry::DbOp;
use sqlx::sqlite::{
    SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions, SqliteSynchronous,
};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tracing::{debug, info, warn};

/// Database connection pool and management
pub struct Database {
    pool: SqlitePool,
    path: PathBuf,
}

impl Database {
    /// Create a new database connection
    ///
    /// This will create the database file if it doesn't exist and run migrations.
    ///
    /// # Arguments
    ///
    /// * `path` - Path to the SQLite database file
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use putio_sync_db::Database;
    /// use std::path::PathBuf;
    ///
    /// #[tokio::main]
    /// async fn main() {
    ///     let db = Database::new(&PathBuf::from("putio.db")).await.unwrap();
    /// }
    /// ```
    pub async fn new<P: AsRef<Path>>(path: P) -> DbResult<Self> {
        let path = path.as_ref();

        // Create parent directory if it doesn't exist
        if let Some(parent) = path.parent() {
            if !parent.exists() {
                std::fs::create_dir_all(parent).map_err(tracked(
                    DbOp::Migrate,
                    "Failed to create database directory",
                ))?;
            }
        }

        debug!("Opening database at: {}", path.display());

        // Create the file 0600 first, so it is never world-readable
        #[cfg(unix)]
        if !path.exists() {
            use std::os::unix::fs::OpenOptionsExt;
            let _ = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(path);
        }

        // Create connection options
        // `filename` takes the path as it is; a `sqlite:` URL would cut it at a `?` or `#`
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            // WAL lets readers and the claiming writer run side by side; the busy timeout
            // makes brief write contention wait instead of failing.
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            // 20 MB page cache per connection (negative means KiB) and temp tables in memory
            .pragma("cache_size", "-20000")
            .pragma("temp_store", "memory")
            .busy_timeout(BUSY_TIMEOUT);

        // Switch an older rollback-journal file to WAL once, before the pool's connections
        // each ask for it: the switch needs an exclusive lock, and SQLite does not wait on
        // the busy timeout for it, so two processes opening at once could fail
        switch_to_wal(path, BUSY_TIMEOUT).await?;

        // Create connection pool
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(options)
            .await
            .map_err(tracked(DbOp::Migrate, "Failed to connect to database"))?;

        let db = Database {
            pool,
            path: path.to_path_buf(),
        };

        // Run migrations
        db.migrate().await?;
        restrict_permissions(path);

        info!("Database initialized at: {}", path.display());

        Ok(db)
    }

    /// Open an existing database read-only, without migrating it or touching its files
    /// (the archive commands, feature 041). Writes through the handle fail.
    pub async fn open_read_only<P: AsRef<Path>>(path: P) -> DbResult<Self> {
        let path = path.as_ref();
        let options = SqliteConnectOptions::new()
            .filename(path)
            .read_only(true)
            .busy_timeout(Duration::from_secs(10));
        let pool = SqlitePoolOptions::new()
            .max_connections(2)
            .connect_with(options)
            .await
            .map_err(tracked(DbOp::Other, "Failed to open database read-only"))?;
        Ok(Database {
            pool,
            path: path.to_path_buf(),
        })
    }

    /// Write a consistent, compact copy of this database to `dest` with `VACUUM INTO` and
    /// return the number of download history rows in it. `dest` must not exist. Safe while
    /// other connections write; the source is not changed (feature 041).
    pub async fn snapshot_to(&self, dest: &Path) -> DbResult<i64> {
        let quoted = dest.to_string_lossy().replace('\'', "''");
        sqlx::query(sqlx::AssertSqlSafe(format!("VACUUM INTO '{quoted}'")))
            .execute(&self.pool)
            .await
            .map_err(tracked(DbOp::Other, "Failed to copy the database"))?;

        let copy = Database::open_read_only(dest).await?;
        let rows = sqlx::query_scalar("SELECT COUNT(*) FROM download_history")
            .fetch_one(copy.pool())
            .await
            .map_err(tracked(DbOp::Other, "Failed to count the copied history"));
        copy.close().await?;
        rows
    }

    /// Get the underlying connection pool
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// The database file, as given to [`Database::new`]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The database file and the journal files SQLite keeps beside it
    pub fn files(&self) -> Vec<PathBuf> {
        let mut files = vec![self.path.clone()];
        for suffix in ["-wal", "-shm", "-journal"] {
            let mut name = self.path.clone().into_os_string();
            name.push(suffix);
            files.push(name.into());
        }
        files
    }

    /// Get a download repository
    pub fn downloads(&self) -> DownloadRepository<'_> {
        DownloadRepository::new(&self.pool)
    }

    /// Get a history repository
    pub fn history(&self) -> HistoryRepository<'_> {
        HistoryRepository::new(&self.pool)
    }

    /// Get a stats repository
    pub fn stats(&self) -> StatsRepository<'_> {
        StatsRepository::new(&self.pool)
    }

    /// Get a queue repository
    pub fn queue(&self) -> QueueRepository<'_> {
        QueueRepository::new(&self.pool)
    }

    /// Get a download sources repository (feature 006)
    pub fn sources(&self) -> SourcesRepository<'_> {
        SourcesRepository::new(&self.pool)
    }

    /// Get the Radarr/Sonarr items repository (feature 011)
    pub fn arr(&self) -> ArrRepository<'_> {
        ArrRepository::new(&self.pool)
    }

    /// Get the release pre-check repository (feature 042)
    pub fn releases(&self) -> ReleasesRepository<'_> {
        ReleasesRepository::new(&self.pool)
    }

    /// Get the held magnets repository (feature 043)
    pub fn held(&self) -> HeldRepository<'_> {
        HeldRepository::new(&self.pool)
    }

    /// What a provider keeps across restarts, for [`putio_sync_client::Provider::set_ledger`]
    /// (feature 071)
    pub fn ledger(&self) -> std::sync::Arc<DbLedger> {
        std::sync::Arc::new(DbLedger::new(self.pool.clone()))
    }

    /// Get the stalled-transfer records repository (feature 074)
    pub fn stalls(&self) -> StallsRepository<'_> {
        StallsRepository::new(&self.pool)
    }

    /// Get the transfer file choices repository (feature 070)
    pub fn choices(&self) -> ChoicesRepository<'_> {
        ChoicesRepository::new(&self.pool)
    }

    /// Get a rule decisions repository (feature 009)
    pub fn rule_decisions(&self) -> RuleDecisionsRepository<'_> {
        RuleDecisionsRepository::new(&self.pool)
    }

    /// Get a stream files repository (feature 022)
    pub fn stream_files(&self) -> StreamFilesRepository<'_> {
        StreamFilesRepository::new(&self.pool)
    }

    /// Get an organise moves repository (feature 023)
    pub fn organise_moves(&self) -> OrganiseMovesRepository<'_> {
        OrganiseMovesRepository::new(&self.pool)
    }

    /// Get a processed torrents repository
    pub fn processed_torrents(&self) -> ProcessedTorrentsRepository<'_> {
        ProcessedTorrentsRepository::new(&self.pool)
    }

    /// Get the transfer holds repository (feature 039)
    pub fn holds(&self) -> HoldsRepository<'_> {
        HoldsRepository::new(&self.pool)
    }

    /// Get the deferred remote deletes repository (feature 025)
    pub fn deferred_deletes(&self) -> DeferredDeletesRepository<'_> {
        DeferredDeletesRepository::new(&self.pool)
    }

    /// Get the daemon flags repository (feature 039)
    pub fn flags(&self) -> FlagsRepository<'_> {
        FlagsRepository::new(&self.pool)
    }

    /// Get the What's new seen-entries repository (feature 017)
    pub fn whats_new(&self) -> WhatsNewRepository<'_> {
        WhatsNewRepository::new(&self.pool)
    }

    /// Get the daily UI usage and error counts repository (feature 072)
    pub fn ui_usage(&self) -> UiUsageRepository<'_> {
        UiUsageRepository::new(&self.pool)
    }

    /// Get the verify runs and problems repository (feature 034)
    pub fn verify(&self) -> VerifyRepository<'_> {
        VerifyRepository::new(&self.pool)
    }

    /// Get the update checker state repository (feature 055)
    pub fn updates(&self) -> UpdatesRepository<'_> {
        UpdatesRepository::new(&self.pool)
    }

    /// Get the Put.io storage runs repository (feature 033)
    pub fn storage(&self) -> StorageRepository<'_> {
        StorageRepository::new(&self.pool)
    }

    /// Get the Recently finished repository (feature 039)
    pub fn finished(&self) -> FinishedRepository<'_> {
        FinishedRepository::new(&self.pool)
    }

    /// The files the Active transfers pipeline is built from (feature 039, R1, R6): every
    /// queued file, the files of `transfer_ids`, and files done within `retention_hours`
    pub async fn pipeline_files(
        &self,
        transfer_ids: &[RemoteId],
        retention_hours: u64,
    ) -> DbResult<Vec<pipeline::PipelineFile>> {
        pipeline::pipeline_files(&self.pool, transfer_ids, retention_hours).await
    }

    /// The pipeline item each of `file_ids` belongs to, when one is still kept (feature 038,
    /// FR-024); the newest item when a file has several
    pub async fn pipeline_item_keys(
        &self,
        file_ids: &[RemoteId],
    ) -> DbResult<std::collections::HashMap<RemoteId, String>> {
        let mut out = std::collections::HashMap::new();
        if file_ids.is_empty() {
            return Ok(out);
        }
        let marks = vec!["?"; file_ids.len()].join(",");
        let sql = format!(
            "SELECT f.file_id, f.item_key FROM pipeline_item_files f \
             JOIN pipeline_items i ON i.key = f.item_key \
             WHERE f.file_id IN ({marks}) ORDER BY i.created_at, i.rowid"
        );
        let mut query = sqlx::query_as::<_, (RemoteId, String)>(sqlx::AssertSqlSafe(sql.as_str()));
        for id in file_ids {
            query = query.bind(id);
        }
        for (id, key) in query.fetch_all(&self.pool).await? {
            out.insert(id, key);
        }
        Ok(out)
    }

    /// How putio-sync got each of `transfer_ids`, when it knows (feature 039):
    /// `arr:<category>` for Radarr/Sonarr releases, else `watch` or `manual`
    pub async fn transfer_origins(
        &self,
        transfer_ids: &[RemoteId],
    ) -> DbResult<std::collections::HashMap<RemoteId, String>> {
        pipeline::transfer_origins(&self.pool, transfer_ids).await
    }

    /// SQLite's `PRAGMA quick_check`; `["ok"]` means healthy (doctor, feature 010)
    pub async fn quick_check(&self) -> DbResult<Vec<String>> {
        sqlx::query_scalar("PRAGMA quick_check")
            .fetch_all(&self.pool)
            .await
            .map_err(tracked(DbOp::Other, "Failed to run quick_check"))
    }

    /// Whether the database can be written: a table and a few kilobytes go in inside a
    /// transaction that is rolled back, so nothing stays behind. A read-only file or a full
    /// volume fails here (doctor).
    pub async fn write_probe(&self) -> DbResult<()> {
        let mut tx = self
            .pool
            .begin()
            .await
            .map_err(tracked(DbOp::Other, "Failed to start the write probe"))?;
        sqlx::query("CREATE TABLE doctor_write_probe (data BLOB)")
            .execute(&mut *tx)
            .await
            .map_err(tracked(DbOp::Other, "Failed to write the probe table"))?;
        sqlx::query("INSERT INTO doctor_write_probe VALUES (zeroblob(16384))")
            .execute(&mut *tx)
            .await
            .map_err(tracked(DbOp::Other, "Failed to write the probe row"))?;
        tx.rollback()
            .await
            .map_err(tracked(DbOp::Other, "Failed to end the write probe"))
    }

    /// Run database migrations
    ///
    /// This creates all necessary tables if they don't exist.
    async fn migrate(&self) -> DbResult<()> {
        debug!("Running database migrations");

        // Create downloads table
        sqlx::query(schema::CREATE_DOWNLOADS_TABLE)
            .execute(&self.pool)
            .await
            .map_err(tracked(DbOp::Migrate, "Failed to create downloads table"))?;

        // Create download_history table
        sqlx::query(schema::CREATE_DOWNLOAD_HISTORY_TABLE)
            .execute(&self.pool)
            .await
            .map_err(tracked(
                DbOp::Migrate,
                "Failed to create download_history table",
            ))?;

        // Create download_stats table
        sqlx::query(schema::CREATE_DOWNLOAD_STATS_TABLE)
            .execute(&self.pool)
            .await
            .map_err(tracked(
                DbOp::Migrate,
                "Failed to create download_stats table",
            ))?;

        // Initialize stats table if empty
        sqlx::query(schema::INIT_DOWNLOAD_STATS)
            .execute(&self.pool)
            .await
            .map_err(tracked(DbOp::Migrate, "Failed to initialize stats"))?;

        // Create download_queue table
        sqlx::query(schema::CREATE_DOWNLOAD_QUEUE_TABLE)
            .execute(&self.pool)
            .await
            .map_err(tracked(
                DbOp::Migrate,
                "Failed to create download_queue table",
            ))?;

        self.add_column_if_missing(
            "download_queue",
            "relative_path",
            "TEXT NOT NULL DEFAULT ''",
        )
        .await?;

        // Existing-file handling (feature 040)
        for (table, column, declaration) in [
            ("download_queue", "save_as", "TEXT"),
            ("download_queue", "fixed_path", "INTEGER NOT NULL DEFAULT 0"),
            ("download_history", "local_path", "TEXT"),
            ("download_history", "outcome", "TEXT"),
            // Download verification (feature 034)
            ("downloads", "crc32", "TEXT"),
            ("downloads", "verify", "TEXT"),
            ("downloads", "verified_at", "TIMESTAMP"),
            ("download_history", "verify", "TEXT"),
            ("download_history", "redownloads", "INTEGER"),
            ("download_queue", "redownload", "INTEGER NOT NULL DEFAULT 0"),
        ] {
            self.add_column_if_missing(table, column, declaration)
                .await?;
        }

        // Create processed_torrents table
        sqlx::query(schema::CREATE_PROCESSED_TORRENTS_TABLE)
            .execute(&self.pool)
            .await
            .map_err(tracked(
                DbOp::Migrate,
                "Failed to create processed_torrents table",
            ))?;

        // Create the download source tables (feature 006)
        for (sql, context) in [
            (
                schema::CREATE_DOWNLOAD_SOURCES_TABLE,
                "Failed to create download_sources table",
            ),
            (
                schema::CREATE_TRANSFER_ORIGINS_TABLE,
                "Failed to create transfer_origins table",
            ),
            // Radarr/Sonarr items (feature 011)
            (
                schema::CREATE_ARR_ITEMS_TABLE,
                "Failed to create arr_items table",
            ),
            (
                schema::CREATE_ARR_ITEM_FILES_TABLE,
                "Failed to create arr_item_files table",
            ),
            (
                schema::CREATE_RULE_DECISIONS_TABLE,
                "Failed to create rule_decisions table",
            ),
            // Stream mode (feature 022)
            (
                schema::CREATE_STREAM_FILES_TABLE,
                "Failed to create stream_files table",
            ),
            // Organise on Put.io (feature 023)
            (
                schema::CREATE_ORGANISE_MOVES_TABLE,
                "Failed to create organise_moves table",
            ),
            // Active transfers pipeline (feature 039)
            (
                schema::CREATE_PIPELINE_HOLDS_TABLE,
                "Failed to create pipeline_holds table",
            ),
            // Pick files inside a transfer (feature 070)
            (
                schema::CREATE_TRANSFER_CHOICES_TABLE,
                "Failed to create transfer_choices table",
            ),
            (
                schema::CREATE_TRANSFER_CHOICE_FILES_TABLE,
                "Failed to create transfer_choice_files table",
            ),
            (
                schema::CREATE_DAEMON_FLAGS_TABLE,
                "Failed to create daemon_flags table",
            ),
            (
                schema::CREATE_PIPELINE_FINISHED_TABLE,
                "Failed to create pipeline_finished table",
            ),
            // Processing pipeline (feature 038)
            (
                schema::CREATE_PIPELINE_ITEMS_TABLE,
                "Failed to create pipeline_items table",
            ),
            (
                schema::CREATE_PIPELINE_STEPS_TABLE,
                "Failed to create pipeline_steps table",
            ),
            (
                schema::CREATE_PIPELINE_ATTEMPTS_TABLE,
                "Failed to create pipeline_attempts table",
            ),
            (
                schema::CREATE_PIPELINE_ITEM_FILES_TABLE,
                "Failed to create pipeline_item_files table",
            ),
            // Subtitles wait for the delete (feature 025)
            (
                schema::CREATE_PIPELINE_DEFERRED_DELETES_TABLE,
                "Failed to create pipeline_deferred_deletes table",
            ),
            // Subtitle translation (feature 026)
            (
                schema::CREATE_TRANSLATION_CALLBACKS_TABLE,
                "Failed to create translation_callbacks table",
            ),
            (
                schema::CREATE_SUBTITLE_PROVENANCE_TABLE,
                "Failed to create subtitle_provenance table",
            ),
            // Release pre-check (feature 042)
            (
                schema::CREATE_RELEASE_CHECKS_TABLE,
                "Failed to create release_checks table",
            ),
            (
                schema::CREATE_RELEASE_REPORTS_TABLE,
                "Failed to create release_reports table",
            ),
            // Held magnets (feature 043)
            (
                schema::CREATE_HELD_MAGNETS_TABLE,
                "Failed to create held_magnets table",
            ),
            (
                schema::CREATE_HOLD_ENDS_TABLE,
                "Failed to create hold_ends table",
            ),
            // What's new (feature 017)
            (
                schema::CREATE_WHATS_NEW_SEEN_TABLE,
                "Failed to create whats_new_seen table",
            ),
            // Put.io storage (feature 033)
            (
                schema::CREATE_STORAGE_RUNS_TABLE,
                "Failed to create storage_runs table",
            ),
            (
                schema::CREATE_STORAGE_RUN_FILES_TABLE,
                "Failed to create storage_run_files table",
            ),
            // Disk and account use over time (feature 064)
            (
                schema::CREATE_USAGE_SAMPLES_TABLE,
                "Failed to create usage_samples table",
            ),
            // Download verification (feature 034)
            (
                schema::CREATE_VERIFY_RUNS_TABLE,
                "Failed to create verify_runs table",
            ),
            (
                schema::CREATE_VERIFY_PROBLEMS_TABLE,
                "Failed to create verify_problems table",
            ),
            // Update checker (feature 055)
            (
                schema::CREATE_UPDATE_STATE_TABLE,
                "Failed to create update_state table",
            ),
            // A provider's own torrents and done files (feature 071)
            (
                schema::CREATE_PROVIDER_TORRENTS_TABLE,
                "Failed to create provider_torrents table",
            ),
            (
                schema::CREATE_PROVIDER_FILE_MARKS_TABLE,
                "Failed to create provider_file_marks table",
            ),
            // Stalled-transfer record (feature 074)
            (
                schema::CREATE_TRANSFER_STALLS_TABLE,
                "Failed to create transfer_stalls table",
            ),
            // UI usage and error counts (feature 072)
            (
                schema::CREATE_UI_USAGE_TABLE,
                "Failed to create ui_usage table",
            ),
        ] {
            sqlx::query(sql)
                .execute(&self.pool)
                .await
                .map_err(tracked(DbOp::Migrate, context))?;
        }

        self.migrate_pipeline_steps_checks().await?;
        self.migrate_id_keys().await?;

        // Create performance indexes
        sqlx::query(schema::CREATE_INDEXES)
            .execute(&self.pool)
            .await
            .map_err(tracked(DbOp::Migrate, "Failed to create indexes"))?;

        info!("Database migrations completed");

        Ok(())
    }

    /// Feature 025 widens the CHECK lists of `pipeline_steps` (kinds `subtitle_scan` and
    /// `subtitles`, skip reason `no_video`) and feature 026 adds the kinds `translate_scan`
    /// and `translate`. SQLite cannot alter a CHECK, so an older table is rebuilt: new
    /// table, copy, drop, rename, in one transaction with foreign keys off so
    /// `pipeline_attempts` and `translation_callbacks` are not cascade-deleted. One rebuild
    /// brings any older table to the current kind list. Idempotent: a table that already
    /// allows `translate` is left alone.
    async fn migrate_pipeline_steps_checks(&self) -> DbResult<()> {
        let stored: Option<(String,)> = sqlx::query_as(
            "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'pipeline_steps'",
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(tracked(
            DbOp::Migrate,
            "Failed to read pipeline_steps schema",
        ))?;
        let Some((sql,)) = stored else {
            return Ok(());
        };
        if sql.contains("'translate'") {
            return Ok(());
        }

        let create_new =
            schema::CREATE_PIPELINE_STEPS_TABLE.replacen("pipeline_steps", "pipeline_steps_new", 1);
        let cols = "id, item_key, stage, branch, position, kind, name, required, changes_files, \
                    state, skip_reason, next_attempt_at, progress";
        let ctx = "Failed to rebuild pipeline_steps";
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(tracked(DbOp::Migrate, ctx))?;
        // foreign_keys cannot change inside a transaction
        sqlx::query("PRAGMA foreign_keys = OFF")
            .execute(&mut *conn)
            .await
            .map_err(tracked(DbOp::Migrate, ctx))?;
        let result: Result<bool, sqlx::Error> = async {
            // IMMEDIATE takes the write lock now, so a second process opening at once
            // waits here instead of failing at its first write
            sqlx::query("BEGIN IMMEDIATE").execute(&mut *conn).await?;
            let steps: Result<bool, sqlx::Error> = async {
                // Another process may have rebuilt it while this one waited for the lock
                let (sql,): (String,) = sqlx::query_as(
                    "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'pipeline_steps'",
                )
                .fetch_one(&mut *conn)
                .await?;
                if sql.contains("'translate'") {
                    return Ok(false);
                }
                sqlx::query("DROP TABLE IF EXISTS pipeline_steps_new")
                    .execute(&mut *conn)
                    .await?;
                sqlx::query(sqlx::AssertSqlSafe(create_new.as_str()))
                    .execute(&mut *conn)
                    .await?;
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "INSERT INTO pipeline_steps_new ({cols}) SELECT {cols} FROM pipeline_steps"
                )))
                .execute(&mut *conn)
                .await?;
                sqlx::query("DROP TABLE pipeline_steps")
                    .execute(&mut *conn)
                    .await?;
                sqlx::query("ALTER TABLE pipeline_steps_new RENAME TO pipeline_steps")
                    .execute(&mut *conn)
                    .await?;
                let broken = sqlx::query("PRAGMA foreign_key_check")
                    .fetch_all(&mut *conn)
                    .await?;
                if !broken.is_empty() {
                    return Err(sqlx::Error::Protocol(
                        "foreign_key_check failed after rebuilding pipeline_steps".into(),
                    ));
                }
                Ok(true)
            }
            .await;
            match steps {
                Ok(rebuilt) => sqlx::query("COMMIT")
                    .execute(&mut *conn)
                    .await
                    .map(|_| rebuilt),
                Err(e) => {
                    let _ = sqlx::query("ROLLBACK").execute(&mut *conn).await;
                    Err(e)
                }
            }
        }
        .await;
        sqlx::query("PRAGMA foreign_keys = ON")
            .execute(&mut *conn)
            .await
            .map_err(tracked(DbOp::Migrate, ctx))?;
        if result.map_err(tracked(DbOp::Migrate, ctx))? {
            info!("Rebuilt pipeline_steps for the subtitle and translation step kinds");
        } else {
            debug!("pipeline_steps rebuilt by another process");
        }
        Ok(())
    }

    /// Feature 069: the eight tables keyed on a file or transfer id declared the key
    /// `INTEGER PRIMARY KEY`, SQLite's row id, which refuses an id that is not a number.
    /// Each such table is rebuilt with the key as `INT PRIMARY KEY NOT NULL`
    /// ([`schema::ID_KEYED_TABLES`]): new table, copy every row, drop, rename, then its
    /// indexes and triggers again from their stored SQL. All of it is one transaction, so
    /// a failure leaves every table as it was. Every value stays the number it was and
    /// no name changes, so an earlier version reads and writes the rebuilt tables.
    /// Idempotent: a table whose stored SQL no longer says `INTEGER PRIMARY KEY` is left
    /// alone.
    async fn migrate_id_keys(&self) -> DbResult<()> {
        let ctx = "Failed to rebuild the tables keyed on an id";
        let mut todo = Vec::new();
        for (table, key, create) in schema::ID_KEYED_TABLES {
            let stored: Option<(String,)> =
                sqlx::query_as("SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?")
                    .bind(table)
                    .fetch_optional(&self.pool)
                    .await
                    .map_err(tracked(DbOp::Migrate, ctx))?;
            if stored.is_some_and(|(sql,)| sql.contains("INTEGER PRIMARY KEY")) {
                todo.push((table, key, create));
            }
        }
        if todo.is_empty() {
            return Ok(());
        }

        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(tracked(DbOp::Migrate, ctx))?;
        // foreign_keys cannot change inside a transaction
        sqlx::query("PRAGMA foreign_keys = OFF")
            .execute(&mut *conn)
            .await
            .map_err(tracked(DbOp::Migrate, ctx))?;
        let result: Result<(), sqlx::Error> = async {
            sqlx::query("BEGIN IMMEDIATE").execute(&mut *conn).await?;
            let rebuilt: Result<(), sqlx::Error> = async {
                for (table, key, create) in &todo {
                    rebuild_id_key(&mut conn, table, key, create).await?;
                }
                let broken = sqlx::query("PRAGMA foreign_key_check")
                    .fetch_all(&mut *conn)
                    .await?;
                if !broken.is_empty() {
                    return Err(sqlx::Error::Protocol(
                        "foreign_key_check failed after rebuilding the id-keyed tables".into(),
                    ));
                }
                Ok(())
            }
            .await;
            match rebuilt {
                Ok(()) => sqlx::query("COMMIT").execute(&mut *conn).await.map(|_| ()),
                Err(e) => {
                    let _ = sqlx::query("ROLLBACK").execute(&mut *conn).await;
                    Err(e)
                }
            }
        }
        .await;
        sqlx::query("PRAGMA foreign_keys = ON")
            .execute(&mut *conn)
            .await
            .map_err(tracked(DbOp::Migrate, ctx))?;
        result.map_err(tracked(DbOp::Migrate, ctx))?;
        info!(
            tables = todo.len(),
            "Rebuilt the tables keyed on a file or transfer id so the key can hold a text id"
        );
        Ok(())
    }

    /// `ALTER TABLE table ADD COLUMN column declaration`, unless the column exists.
    /// Another process may be upgrading the same database (a command run while the daemon
    /// starts), so a column that appears between the check and the `ALTER` is fine too.
    async fn add_column_if_missing(
        &self,
        table: &str,
        column: &str,
        declaration: &str,
    ) -> DbResult<()> {
        if self.column_exists(table, column).await? {
            return Ok(());
        }
        let added = sqlx::query(sqlx::AssertSqlSafe(format!(
            "ALTER TABLE {table} ADD COLUMN {column} {declaration}"
        )))
        .execute(&self.pool)
        .await;
        match added {
            Ok(_) => info!(table, column, "Added database column"),
            Err(e) => {
                if !self.column_exists(table, column).await.unwrap_or(false) {
                    return Err(tracked(DbOp::Migrate, "Failed to add column")(e));
                }
                debug!(table, column, "Database column added by another process");
            }
        }
        Ok(())
    }

    async fn column_exists(&self, table: &str, column: &str) -> DbResult<bool> {
        let (count,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM pragma_table_info(?) WHERE name = ?")
                .bind(table)
                .bind(column)
                .fetch_one(&self.pool)
                .await
                .map_err(tracked(DbOp::Migrate, "Failed to read table columns"))?;
        Ok(count > 0)
    }

    /// Close the database connection
    pub async fn close(self) -> DbResult<()> {
        self.pool.close().await;
        Ok(())
    }
}

/// Rebuild one table of [`schema::ID_KEYED_TABLES`] inside the caller's transaction
async fn rebuild_id_key(
    conn: &mut sqlx::SqliteConnection,
    table: &str,
    key: &str,
    create: &str,
) -> Result<(), sqlx::Error> {
    let run = |sql: String| sqlx::query(sqlx::AssertSqlSafe(sql));
    let new = format!("{table}_new");
    let columns = |of: &str| {
        sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!(
            "SELECT name FROM pragma_table_info('{of}') ORDER BY cid"
        )))
    };
    // The table's own indexes and triggers go with it; they are made again afterwards
    let extras: Vec<String> = sqlx::query_scalar(
        "SELECT sql FROM sqlite_master \
         WHERE tbl_name = ? AND type IN ('index', 'trigger') AND sql IS NOT NULL ORDER BY rowid",
    )
    .bind(table)
    .fetch_all(&mut *conn)
    .await?;

    run(format!("DROP TABLE IF EXISTS {new}"))
        .execute(&mut *conn)
        .await?;
    run(create.replacen(table, &new, 1))
        .execute(&mut *conn)
        .await?;
    // Every column both tables have; the current schema has every column an earlier one
    // had, and a row is refused rather than lost if that ever stops being so
    let old_columns = columns(table).fetch_all(&mut *conn).await?;
    let new_columns = columns(&new).fetch_all(&mut *conn).await?;
    if let Some(missing) = old_columns.iter().find(|c| !new_columns.contains(c)) {
        return Err(sqlx::Error::Protocol(format!(
            "{table}.{missing} has no place in the rebuilt table"
        )));
    }
    let cols = old_columns.join(", ");
    // In key order, so rows come back in the order they did when the key was the row id
    run(format!(
        "INSERT INTO {new} ({cols}) SELECT {cols} FROM {table} ORDER BY {key}"
    ))
    .execute(&mut *conn)
    .await?;
    let count = |of: &str| {
        sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {of}")))
    };
    let before = count(table).fetch_one(&mut *conn).await?;
    let after = count(&new).fetch_one(&mut *conn).await?;
    if before != after {
        return Err(sqlx::Error::Protocol(format!(
            "{table} has {before} rows and its rebuilt copy {after}"
        )));
    }
    run(format!("DROP TABLE {table}"))
        .execute(&mut *conn)
        .await?;
    run(format!("ALTER TABLE {new} RENAME TO {table}"))
        .execute(&mut *conn)
        .await?;
    for sql in extras {
        run(sql).execute(&mut *conn).await?;
    }
    Ok(())
}

/// Set 0600 on the database file and its `-wal` and `-shm` files (Unix only; best effort)
pub fn restrict_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for suffix in ["", "-wal", "-shm"] {
            let mut name = path.as_os_str().to_owned();
            name.push(suffix);
            let file = std::path::PathBuf::from(name);
            if file.exists() {
                let _ = std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600));
            }
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// How long a connection waits on another process's lock
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// Put the database at `path` in WAL mode on one connection, retrying while another
/// process holds a lock, for up to `wait`. A file already in WAL mode returns at once. A
/// filesystem that keeps another mode is warned about and used as it is, as before.
async fn switch_to_wal(path: &Path, wait: Duration) -> DbResult<()> {
    use sqlx::Connection;
    let ctx = "Failed to switch the database to WAL";
    // Short per attempt, so all attempts together stay near `wait`
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(true)
        .busy_timeout(wait.min(Duration::from_secs(1)));
    let deadline = std::time::Instant::now() + wait;
    loop {
        let attempt: Result<String, sqlx::Error> = async {
            let mut conn = sqlx::SqliteConnection::connect_with(&options).await?;
            let mode: (String,) = sqlx::query_as("PRAGMA journal_mode = WAL")
                .fetch_one(&mut conn)
                .await?;
            conn.close().await?;
            Ok(mode.0)
        }
        .await;
        let locked = match &attempt {
            Ok(mode) if mode.eq_ignore_ascii_case("wal") => return Ok(()),
            // SQLite answers with the old mode when it could not change it
            Ok(_) => true,
            // SQLITE_BUSY and its extended codes (BUSY_RECOVERY, BUSY_SNAPSHOT, …)
            Err(sqlx::Error::Database(e)) => e
                .code()
                .and_then(|c| c.parse::<i32>().ok())
                .is_some_and(|c| c & 0xff == 5),
            Err(_) => false,
        };
        if !locked || std::time::Instant::now() >= deadline {
            return match attempt {
                Ok(mode) => {
                    warn!(mode = %mode, "The database could not be switched to WAL; using it as it is");
                    Ok(())
                }
                Err(e) => Err(tracked(DbOp::Migrate, ctx)(e)),
            };
        }
        debug!("Database is locked by another process; retrying the switch to WAL");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[tokio::test]
    async fn test_database_creation() {
        let temp_dir = TempDir::new().unwrap();
        let db_path = temp_dir.path().join("test.db");

        let db = Database::new(&db_path).await.unwrap();
        assert!(db_path.exists());

        db.close().await.unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn database_files_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let temp_dir = TempDir::new().unwrap();
        let db_path = temp_dir.path().join("private.db");
        let db = Database::new(&db_path).await.unwrap();
        for suffix in ["", "-wal", "-shm"] {
            let mut name = db_path.as_os_str().to_owned();
            name.push(suffix);
            let mode = std::fs::metadata(&name).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "{suffix}");
        }
        db.close().await.unwrap();
    }

    #[tokio::test]
    async fn snapshot_copies_history_while_another_connection_writes() {
        let temp_dir = TempDir::new().unwrap();
        let db_path = temp_dir.path().join("live.db");
        let daemon = Database::new(&db_path).await.unwrap();
        for id in 1..=3 {
            daemon
                .history()
                .insert(
                    id,
                    "a.mkv",
                    10,
                    models::HistoryAction::Downloaded,
                    None,
                    None,
                )
                .await
                .unwrap();
        }

        // The archive command's own read-only handle, with the daemon's still open
        let reader = Database::open_read_only(&db_path).await.unwrap();
        daemon
            .history()
            .insert(
                4,
                "b.mkv",
                10,
                models::HistoryAction::Downloaded,
                None,
                None,
            )
            .await
            .unwrap();
        let copy_path = temp_dir.path().join("copy.sqlite");
        assert_eq!(reader.snapshot_to(&copy_path).await.unwrap(), 4);

        let copy = Database::open_read_only(&copy_path).await.unwrap();
        assert_eq!(copy.history().count(None, None).await.unwrap(), 4);
        assert_eq!(daemon.history().count(None, None).await.unwrap(), 4);
    }

    #[tokio::test]
    async fn read_only_handle_cannot_write_or_create() {
        let temp_dir = TempDir::new().unwrap();
        assert!(Database::open_read_only(temp_dir.path().join("missing.db"))
            .await
            .is_err());

        let db_path = temp_dir.path().join("live.db");
        Database::new(&db_path)
            .await
            .unwrap()
            .close()
            .await
            .unwrap();
        let reader = Database::open_read_only(&db_path).await.unwrap();
        let wrote = reader
            .history()
            .insert(
                1,
                "a.mkv",
                10,
                models::HistoryAction::Downloaded,
                None,
                None,
            )
            .await;
        assert!(wrote.is_err());
    }

    #[tokio::test]
    async fn test_database_creates_directory() {
        let temp_dir = TempDir::new().unwrap();
        let db_path = temp_dir.path().join("nested").join("dir").join("test.db");

        let db = Database::new(&db_path).await.unwrap();
        assert!(db_path.exists());
        assert!(db_path.parent().unwrap().exists());

        db.close().await.unwrap();
    }

    /// Feature 040 columns reach a database made before them, and a re-run keeps them
    #[tokio::test]
    async fn existing_file_columns_are_added_once() {
        let temp_dir = TempDir::new().unwrap();
        let db_path = temp_dir.path().join("test.db");
        let db = Database::new(&db_path).await.unwrap();
        sqlx::query("ALTER TABLE download_queue DROP COLUMN save_as")
            .execute(db.pool())
            .await
            .unwrap();
        sqlx::query("ALTER TABLE download_history DROP COLUMN outcome")
            .execute(db.pool())
            .await
            .unwrap();
        db.close().await.unwrap();

        for _ in 0..2 {
            let db = Database::new(&db_path).await.unwrap();
            for (table, column) in [
                ("download_queue", "save_as"),
                ("download_queue", "fixed_path"),
                ("download_history", "local_path"),
                ("download_history", "outcome"),
            ] {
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

    #[tokio::test]
    async fn test_database_migrations_run() {
        let temp_dir = TempDir::new().unwrap();
        let db_path = temp_dir.path().join("test.db");

        let db = Database::new(&db_path).await.unwrap();

        // Verify tables exist by querying them
        let result = sqlx::query("SELECT COUNT(*) FROM downloads")
            .fetch_one(db.pool())
            .await;
        assert!(result.is_ok());

        let result = sqlx::query("SELECT COUNT(*) FROM download_history")
            .fetch_one(db.pool())
            .await;
        assert!(result.is_ok());

        let result = sqlx::query("SELECT COUNT(*) FROM download_stats")
            .fetch_one(db.pool())
            .await;
        assert!(result.is_ok());

        db.close().await.unwrap();
    }

    #[tokio::test]
    async fn migrate_adds_the_pipeline_tables_to_an_existing_database() {
        let temp_dir = TempDir::new().unwrap();
        let db_path = temp_dir.path().join("test.db");

        // A database from before feature 039, with a queued file
        let db = Database::new(&db_path).await.unwrap();
        for table in ["pipeline_holds", "daemon_flags", "pipeline_finished"] {
            sqlx::query(sqlx::AssertSqlSafe(format!("DROP TABLE {table}")))
                .execute(db.pool())
                .await
                .unwrap();
        }
        db.queue()
            .add(1, "a.mkv", 10, "", "", 0, models::QueueStatus::Pending)
            .await
            .unwrap();
        db.close().await.unwrap();

        let db = Database::new(&db_path).await.unwrap();
        for table in ["pipeline_holds", "daemon_flags", "pipeline_finished"] {
            let result = sqlx::query(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
                .fetch_one(db.pool())
                .await;
            assert!(result.is_ok(), "{table} exists");
        }
        assert!(db.queue().get_by_file_id(1).await.unwrap().is_some());
        let bad = sqlx::query(
            "INSERT INTO pipeline_finished (key, name, size, outcome, done_at) \
             VALUES ('k', 'n', 1, 'other', CURRENT_TIMESTAMP)",
        )
        .execute(db.pool())
        .await;
        assert!(bad.is_err(), "outcome is done or failed");
        db.close().await.unwrap();
    }

    /// Feature 038: the pipeline tables exist, check their states, and drop steps and
    /// attempts with their item
    #[tokio::test]
    async fn pipeline_tables_check_states_and_cascade() {
        let temp_dir = TempDir::new().unwrap();
        let db = Database::new(&temp_dir.path().join("test.db"))
            .await
            .unwrap();
        let pool = db.pool();
        sqlx::query("INSERT INTO pipeline_items (key, name, source, stage, state) VALUES ('transfer:1', 'n', 'arr', 'pre_processing', 'running')")
            .execute(pool).await.unwrap();
        let bad = sqlx::query("INSERT INTO pipeline_items (key, name, source, stage, state) VALUES ('transfer:2', 'n', 'arr', 'pre_processing', 'weird')")
            .execute(pool).await;
        assert!(bad.is_err(), "state is checked");
        let step = sqlx::query("INSERT INTO pipeline_steps (item_key, stage, kind, name, state) VALUES ('transfer:1', 'post_processing', 'hook', 'tidy', 'waiting')")
            .execute(pool).await.unwrap().last_insert_rowid();
        sqlx::query("INSERT INTO pipeline_attempts (step_id, n, output) VALUES (?, 1, 'x')")
            .bind(step)
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO pipeline_item_files (item_key, file_id) VALUES ('transfer:1', 7)")
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM pipeline_items WHERE key = 'transfer:1'")
            .execute(pool)
            .await
            .unwrap();
        for table in ["pipeline_steps", "pipeline_attempts", "pipeline_item_files"] {
            let n: i64 =
                sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
                    .fetch_one(pool)
                    .await
                    .unwrap();
            assert_eq!(n, 0, "{table} follows its item");
        }
        db.close().await.unwrap();
    }

    /// Only a column that is there afterwards excuses a failed `ALTER TABLE`
    #[tokio::test]
    async fn a_column_that_cannot_be_added_is_an_error() {
        let temp_dir = TempDir::new().unwrap();
        let db = Database::new(temp_dir.path().join("test.db"))
            .await
            .unwrap();
        let error = db
            .add_column_if_missing("no_such_table", "save_as", "TEXT")
            .await
            .unwrap_err();
        assert!(error.to_string().contains("no such table"), "{error}");
    }

    /// A database from before features 039, 040, 042 and 043 gets all their tables,
    /// columns and indexes in one run, keeping its rows
    #[tokio::test]
    async fn migrate_upgrades_a_database_from_before_039_and_040_to_043() {
        let temp_dir = TempDir::new().unwrap();
        let db_path = temp_dir.path().join("test.db");
        let tables = [
            "pipeline_holds",
            "daemon_flags",
            "pipeline_finished",
            "release_checks",
            "release_reports",
            "held_magnets",
            "hold_ends",
            "whats_new_seen",
            "storage_run_files",
            "storage_runs",
        ];

        let db = Database::new(&db_path).await.unwrap();
        db.queue()
            .add(1, "a.mkv", 10, "", "", 0, models::QueueStatus::Pending)
            .await
            .unwrap();
        for table in tables {
            sqlx::query(sqlx::AssertSqlSafe(format!("DROP TABLE {table}")))
                .execute(db.pool())
                .await
                .unwrap();
        }
        for (table, column) in [
            ("download_queue", "save_as"),
            ("download_queue", "fixed_path"),
            ("download_history", "local_path"),
            ("download_history", "outcome"),
        ] {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "ALTER TABLE {table} DROP COLUMN {column}"
            )))
            .execute(db.pool())
            .await
            .unwrap();
        }
        db.close().await.unwrap();

        let db = Database::new(&db_path).await.unwrap();
        for table in tables {
            let result = sqlx::query(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}")))
                .fetch_one(db.pool())
                .await;
            assert!(result.is_ok(), "{table} exists");
        }
        for index in [
            "idx_download_sources_transfer_id",
            "idx_release_checks_transfer_id",
            "idx_held_magnets_next_at",
        ] {
            let (count,): (i64,) = sqlx::query_as(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = ?",
            )
            .bind(index)
            .fetch_one(db.pool())
            .await
            .unwrap();
            assert_eq!(count, 1, "{index}");
        }
        let item = db.queue().get_by_file_id(1).await.unwrap().unwrap();
        assert!(!item.fixed_path);
        assert_eq!(item.save_as, None);
        db.close().await.unwrap();
    }
}
