//! Daemon orchestrator for Put.io sync operations
//!
//! The PutioDaemon coordinates all sync operations including:
//! - File watching for torrent/magnet files
//! - Download management and synchronization
//! - API server (when enabled)

use crate::error::DaemonResult;
use crate::give_up::GiveUpSettings;
use putio_sync_client::RemoteId;
use putio_sync_client::{Provider, PutioApiClient};
use putio_sync_core::cleanup::EmptyFolderCleanup;
use putio_sync_core::config::PrecheckConfig;
use putio_sync_core::stall::{StallChange, StallTracker, StalledOwner};
use putio_sync_db::Database;
use putio_sync_dlna::MediaServer;
use putio_sync_doctor::Doctor;
use putio_sync_download::pipeline::Counts;
use putio_sync_download::{DownloadConfig, DownloadManager, DownloadResult};
use putio_sync_file_manager::watcher::WatcherConfig;
use putio_sync_file_manager::TorrentWatcher;
use putio_sync_precheck::Prechecker;
use putio_sync_storage::StorageService;
use putio_sync_telemetry::{PipelineStage, PipelineState};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use tokio::sync::{watch, RwLock};
use tracing::{debug, error, info, warn};

/// Configuration for the daemon
///
/// This is a simplified config structure. In practice, this would
/// be loaded from the main application's config.
#[derive(Debug, Clone)]
pub struct DaemonConfig {
    /// Put.io OAuth token
    pub oauth_token: String,
    /// Database path
    pub database_path: Option<PathBuf>,
    /// Download settings for the local download manager, from `[download]` via
    /// `DownloadConfig::from(&config.download)` (target directory, workers, retries,
    /// bandwidth limit, `skip_existing`, ...)
    pub download: DownloadConfig,
    /// Directories to watch for torrents/magnets
    pub watch_dirs: Vec<PathBuf>,
    /// Watch interval in seconds
    pub watch_interval: u64,
    /// Put.io sync interval in seconds
    pub download_interval: u64,
    /// Parent folder ID for transfers
    pub parent_id: Option<i64>,
    /// Delete torrent/magnet files after upload
    pub delete_after_upload: bool,
    /// Move uploaded torrent/magnet files here (`watch.archive_directory`); wins over
    /// `delete_after_upload`
    pub archive_dir: Option<PathBuf>,
    /// Enable file watcher (can be toggled at runtime via API)
    pub watch_enabled: bool,
    /// Enable API mode (use API server for downloads instead of local manager)
    pub api_enabled: bool,
    /// API server URL (required if api_enabled is true)
    pub api_url: Option<String>,
    /// Time without new bytes before a downloading Put.io transfer is stalled
    pub stall_threshold: Duration,
    /// Seconds between checks of the Put.io transfer list for stalls
    pub stall_check_interval: u64,
    /// Hours a finished transfer stays in the Active page's Recently finished list
    pub finished_retention_hours: u64,
    /// The release check for watch files (042), from `Config::resolve_precheck`. `None`
    /// uploads them unchecked.
    pub precheck: Option<PrecheckConfig>,
    /// What happens to a transfer stalled for `give_up_after_days` (feature 074)
    pub give_up: GiveUpSettings,
}

/// Days the release checks and reports are kept (042 research R10)
const RELEASE_KEEP_DAYS: i64 = 400;

/// How often the pipeline loop sets `putio_sync_pipeline_items` (feature 039)
pub const PIPELINE_TICK: Duration = Duration::from_secs(10);
/// How old the Put.io list may be for the pipeline loop (R3): with no page open,
/// Put.io is asked at most once per this; open pages ask every 10 s and the loop reuses
/// their list
pub const PIPELINE_MAX_AGE: Duration = Duration::from_secs(60);
/// The pipeline loop's tick while Put.io lists no transfers and nothing is queued; it
/// returns to [`PIPELINE_TICK`] on the first tick that finds activity
pub const PIPELINE_IDLE_TICK: Duration = PIPELINE_MAX_AGE;
/// How long a shutdown waits for the download workers before it gives up on them. Docker
/// sends SIGKILL ten seconds after SIGTERM, so this leaves time to close the database.
pub const SHUTDOWN_DEADLINE: Duration = Duration::from_secs(7);

/// (Put.io sync interval, queue worker interval) in seconds.
/// The sync loop used to run on `watch_interval`, which made `--download-interval` a no-op.
fn loop_intervals(config: &DaemonConfig) -> (u64, u64) {
    (config.download_interval, config.watch_interval)
}

impl Default for DaemonConfig {
    fn default() -> Self {
        Self {
            oauth_token: String::new(),
            database_path: None,
            download: DownloadConfig::default(),
            watch_dirs: Vec::new(),
            watch_interval: 60,
            download_interval: 300,
            parent_id: None,
            delete_after_upload: false,
            archive_dir: None,
            watch_enabled: true,
            api_enabled: false,
            api_url: None,
            stall_threshold: Duration::from_secs(6 * 3600),
            stall_check_interval: 600,
            finished_retention_hours: 24,
            precheck: None,
            give_up: GiveUpSettings::default(),
        }
    }
}

/// Download mode for the daemon
///
/// Determines whether downloads are handled locally or through an API server.
pub enum DownloadMode {
    /// Local mode - daemon manages downloads directly (shared with API for hot reload)
    Local(Arc<DownloadManager>),
    /// Remote mode - daemon uses API server for downloads
    Remote {
        /// API server base URL
        api_url: String,
        /// HTTP client for API requests
        client: reqwest::Client,
    },
}

/// Main daemon orchestrator
///
/// Coordinates all sync operations and manages the lifecycle of:
/// - API client
/// - Database
/// - Download manager (local or remote)
/// - File watcher
/// - Config watcher
pub struct PutioDaemon {
    /// Current configuration (thread-safe)
    config: Arc<RwLock<DaemonConfig>>,
    /// The provider every job talks to: Put.io unless [`Self::with_provider`] gave another
    client: Option<Arc<dyn Provider>>,
    /// The Put.io client, when the provider is Put.io: for the jobs that are Put.io's own
    putio: Option<Arc<PutioApiClient>>,
    /// A provider handed in before [`Self::initialize`] (feature 071)
    given: Option<Arc<dyn Provider>>,
    /// `[watch] provider`: the provider the watch folders add to; `None` is the default
    watch_provider: Option<String>,
    /// Database connection
    database: Option<Arc<Database>>,
    /// Download mode (local or remote API)
    download_mode: Option<DownloadMode>,
    /// File watcher for torrents/magnets (shared with API for hot reload)
    file_watcher: Option<Arc<TorrentWatcher>>,
    /// Empty-folder cleanup run daily (shared with the API)
    cleanup: Option<Arc<EmptyFolderCleanup>>,
    /// Put.io storage gauges and the opt-in daily free-up (shared with the API)
    storage: Option<Arc<StorageService>>,
    /// Stalled-transfer verdicts, fed by the stall check task and read by the API
    stall_tracker: Arc<StallTracker>,
    /// The arr service, which owns the transfers Radarr and Sonarr sent (feature 074)
    stalled_owner: Option<Arc<dyn StalledOwner>>,
    /// Scheduled health checks (shared with the API)
    doctor: Option<Arc<Doctor>>,
    /// The processing pipeline (feature 038), fed by the pipeline loop (shared with the API)
    pipeline: Option<Arc<putio_sync_pipeline::Pipeline>>,
    /// DLNA media server, stopped on shutdown so players hear the goodbye (feature 022)
    media_server: Option<Arc<MediaServer>>,
    /// Stops the daemon the way Ctrl+C does, for an update's restart (feature 055)
    stop: Arc<tokio::sync::Notify>,
    /// Bumped by [`DaemonHandle::apply`]: wakes the loops to read their settings again
    reconfigured: Arc<watch::Sender<u64>>,
    /// The Put.io sync interval the sync loop follows
    sync_interval: Arc<watch::Sender<u64>>,
}

/// What `--watch-interval` and `--download-interval` pin, when given. A pinned interval
/// is not changed by the config file or a settings save.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pins {
    /// Seconds between watch-folder scans, instead of `watch.refresh_cycle`
    pub watch_interval: Option<u64>,
    /// Seconds between Put.io syncs, instead of `sync.interval_secs`
    pub download_interval: Option<u64>,
}

/// A way to change the running daemon's settings from outside it (the config hub's
/// subscriber). Cheap to clone; stays valid while the daemon runs.
#[derive(Clone)]
pub struct DaemonHandle {
    config: Arc<RwLock<DaemonConfig>>,
    reconfigured: Arc<watch::Sender<u64>>,
    sync_interval: Arc<watch::Sender<u64>>,
    stall_tracker: Arc<StallTracker>,
    pins: Pins,
}

impl DaemonHandle {
    /// Pin the intervals the command line gave
    pub fn with_pins(mut self, pins: Pins) -> Self {
        self.pins = pins;
        self
    }

    /// Take the settings the loops follow from `config`: whether watching is on, the
    /// scan interval (`watch.refresh_cycle`), `delete_after_upload`, the archive folder,
    /// the Put.io sync interval (`sync.interval_secs`), the stall threshold and check
    /// interval and how long finished transfers stay listed. Then wake the loops, so a
    /// shorter interval or a switch to "on" takes effect now.
    ///
    /// Not live here: the watch folder list and parent folder, which the file watcher
    /// itself takes (the API's apply step hands them over), and the download settings.
    pub async fn apply(&self, config: &putio_sync_core::config::Config) {
        let sync_interval = {
            let mut daemon = self.config.write().await;
            daemon.watch_enabled = config.watch.enabled;
            daemon.watch_interval = self
                .pins
                .watch_interval
                .unwrap_or_else(|| u64::from(config.watch.refresh_cycle))
                .max(1);
            daemon.download_interval = self
                .pins
                .download_interval
                .unwrap_or(config.sync.interval_secs)
                .max(1);
            daemon.delete_after_upload = config.watch.delete_after_upload;
            daemon.archive_dir = config.watch.archive_directory.clone();
            daemon.stall_threshold =
                Duration::from_secs(config.transfers.stall_threshold_hours.saturating_mul(3600));
            daemon.stall_check_interval = config.transfers.stall_check_interval_secs;
            daemon.finished_retention_hours = config.transfers.finished_retention_hours;
            daemon.give_up = GiveUpSettings::from_config(config);
            self.stall_tracker.set_threshold(daemon.stall_threshold);
            daemon.download_interval
        };
        self.sync_interval.send_if_modified(|current| {
            let changed = *current != sync_interval;
            *current = sync_interval;
            changed
        });
        self.reconfigured.send_modify(|n| *n += 1);
    }
}

impl PutioDaemon {
    /// Create a new daemon with the given configuration
    pub fn new(config: DaemonConfig) -> Self {
        Self {
            stall_tracker: Arc::new(StallTracker::new(config.stall_threshold)),
            stalled_owner: None,
            sync_interval: Arc::new(watch::channel(config.download_interval).0),
            config: Arc::new(RwLock::new(config)),
            client: None,
            putio: None,
            given: None,
            watch_provider: None,
            database: None,
            download_mode: None,
            file_watcher: None,
            cleanup: None,
            storage: None,
            doctor: None,
            pipeline: None,
            media_server: None,
            stop: Arc::new(tokio::sync::Notify::new()),
            reconfigured: Arc::new(watch::channel(0).0),
        }
    }

    /// A handle for changing this daemon's settings while it runs
    pub fn handle(&self) -> DaemonHandle {
        DaemonHandle {
            config: self.config.clone(),
            reconfigured: self.reconfigured.clone(),
            sync_interval: self.sync_interval.clone(),
            stall_tracker: self.stall_tracker.clone(),
            pins: Pins::default(),
        }
    }

    /// Run on `provider` and not on Put.io (feature 071). `oauth_token` is then not
    /// used, and nothing is sent to Put.io. Call it before [`Self::initialize`].
    pub fn with_provider(mut self, provider: Arc<dyn Provider>) -> Self {
        self.given = Some(provider);
        self
    }

    /// The Put.io client among the providers given with [`Self::with_provider`], for the
    /// jobs only Put.io has ([`Self::get_putio`]). Call it before [`Self::initialize`].
    pub fn with_putio(mut self, putio: Arc<PutioApiClient>) -> Self {
        self.putio = Some(putio);
        self
    }

    /// The provider the watch folders add to, by name (`[watch] provider`, feature 071).
    /// Unset is the default provider.
    pub fn with_watch_provider(mut self, name: Option<String>) -> Self {
        self.watch_provider = name;
        self
    }

    /// Run `cleanup` once a day while its `[cleanup] enabled` is on. The same service
    /// should be given to the API so manual and daily runs never overlap.
    pub fn with_cleanup(mut self, cleanup: Arc<EmptyFolderCleanup>) -> Self {
        self.cleanup = Some(cleanup);
        self
    }

    /// Refresh the Put.io storage gauges and run `storage`'s automatic free-up while
    /// `[storage] auto_free` is on. The same service should be given to the API.
    pub fn with_storage(mut self, storage: Arc<StorageService>) -> Self {
        self.storage = Some(storage);
        self
    }

    /// Run `doctor`'s checks every `[doctor] interval_minutes` while enabled. The same
    /// doctor should be given to the API so its page shows the scheduled runs.
    pub fn with_doctor(mut self, doctor: Arc<Doctor>) -> Self {
        self.doctor = Some(doctor);
        self
    }

    /// Advance `pipeline` (feature 038) on every pipeline tick. The same service should be
    /// given to the API. Call it before [`Self::start`].
    pub fn with_pipeline(mut self, pipeline: Arc<putio_sync_pipeline::Pipeline>) -> Self {
        self.pipeline = Some(pipeline);
        self
    }

    /// Call `notify_one` on this to stop [`Self::start`] the way Ctrl+C does
    pub fn stop_handle(&self) -> Arc<tokio::sync::Notify> {
        self.stop.clone()
    }

    /// Hand stalled transfers that `owner` owns (Radarr and Sonarr grabs) back to it
    /// (feature 074). Without one, every transfer follows `[transfers] stalled_action`.
    /// Call it before [`Self::start`].
    pub fn with_stalled_owner(mut self, owner: Arc<dyn StalledOwner>) -> Self {
        self.stalled_owner = Some(owner);
        self
    }

    /// Stop `media_server` when the daemon shuts down, so it announces that it is leaving.
    /// The same handle should be given to the API.
    pub fn with_media_server(mut self, media_server: Arc<MediaServer>) -> Self {
        self.media_server = Some(media_server);
        self
    }

    /// Initialize all daemon components
    ///
    /// This sets up:
    /// - API client
    /// - Database connection
    /// - Download manager
    /// - File watcher
    /// - Config watcher (if enabled)
    pub async fn initialize(&mut self) -> DaemonResult<()> {
        let config = self.config.read().await;
        info!("Initializing Put.io sync daemon...");

        // Initialize API client
        let client: Arc<dyn Provider> = match self.given.clone() {
            Some(provider) => provider,
            None => {
                let putio = Arc::new(PutioApiClient::new(config.oauth_token.clone()));
                self.putio = Some(putio.clone());
                putio
            }
        };
        self.client = Some(client.clone());
        info!("API client initialized");

        // Initialize database (if path provided)
        if let Some(ref db_path) = config.database_path {
            match Database::new(db_path).await {
                Ok(db) => {
                    let db = Arc::new(db);
                    // Real-Debrid keeps which torrents are putio-sync's here (071)
                    client.set_ledger(db.ledger());
                    self.database = Some(db.clone());
                    info!("Database initialized: {}", db_path.display());
                    // Stall ages survive a restart (074)
                    restore_stalls(&db, &self.stall_tracker).await;
                }
                Err(e) => {
                    warn!(
                        "Failed to initialize database at {}: {}",
                        db_path.display(),
                        e
                    );
                    warn!("Continuing without database (download tracking disabled)");
                }
            }
        } else {
            info!("No database path configured, running without persistence");
        }

        // Initialize download mode (local or remote API)
        if config.api_enabled {
            // API mode - use remote API server for downloads
            let api_url = config.api_url.as_ref().ok_or_else(|| {
                crate::error::DaemonError::ConfigError(
                    "API URL is required when api_enabled is true".to_string(),
                )
            })?;

            let http_client = reqwest::Client::new();
            self.download_mode = Some(DownloadMode::Remote {
                api_url: api_url.clone(),
                client: http_client,
            });
            info!("Download mode: Remote API ({})", api_url);
        } else {
            // Local mode - create own download manager
            let download_config = config.download.clone();

            let download_manager = if let Some(ref db) = self.database {
                DownloadManager::new(client.clone(), db.clone(), download_config)
            } else {
                DownloadManager::new_without_database(client.clone(), download_config)
            };
            // Before any worker starts: a crash leaves rows in `downloading`, which no
            // worker claims again
            if let Err(e) = download_manager.recover_interrupted().await {
                warn!("{}", e);
            }
            // A pause or slow-down set before a restart keeps its end time
            if let Err(e) = download_manager.restore_bandwidth_override().await {
                warn!("Failed to restore the bandwidth override: {}", e);
            }

            // Wrap in Arc for sharing with API (hot reload support via internal config RwLock)
            self.download_mode = Some(DownloadMode::Local(Arc::new(download_manager)));
            info!("Download mode: Local");
        }

        // Initialize file watcher (shared Arc for hot reload via API). Always built: a
        // folder added later is picked up by the next scan, and with none a scan does
        // nothing.
        let file_watcher = TorrentWatcher::from_config(WatcherConfig {
            archive_dir: config.archive_dir.clone(),
            delete_after_upload: config.delete_after_upload,
            ..WatcherConfig::new(
                config.watch_dirs.clone(),
                config.parent_id,
                config.watch_interval,
            )
        });
        let file_watcher = Arc::new(match &config.precheck {
            Some(precheck) => file_watcher.with_precheck(Arc::new(Prechecker::new(
                precheck.clone(),
                config.download.rules.clone(),
            ))),
            None => file_watcher,
        });
        self.file_watcher = Some(file_watcher);
        if config.watch_dirs.is_empty() {
            info!("No watch directories configured yet; the file watcher scans none");
        } else {
            info!(
                "File watcher initialized for {} directories",
                config.watch_dirs.len()
            );
        }

        info!("Daemon initialization complete");
        Ok(())
    }

    /// Start the daemon
    ///
    /// This spawns independent async tasks for:
    /// - File watch events (torrent/magnet scanner)
    /// - Download synchronization
    ///
    /// Each task manages its own timing and runs independently.
    pub async fn start(&mut self) -> DaemonResult<()> {
        info!("Starting Put.io sync daemon");

        // Ensure daemon is initialized
        if self.client.is_none() {
            self.initialize().await?;
        }

        // Spawn watch task if file watcher is configured
        // The watcher adds .torrent files to one provider: the one `[watch] provider`
        // names, else the default. On a provider that takes none the task is not started.
        let watch_client = self.client.as_ref().and_then(|client| {
            putio_sync_client::member(client, self.watch_provider.as_deref())
                .map_err(|e| warn!(error = %e, "Watch folders are off"))
                .ok()
        });
        let takes_torrents = watch_client
            .as_ref()
            .is_some_and(|client| client.capabilities().torrent_file);
        let watch_task = if self.file_watcher.is_some() && takes_torrents && self.database.is_some()
        {
            // Clone Arc (cheap) - watcher remains accessible for API hot reload
            let watcher = self.file_watcher.clone().unwrap();
            let client = watch_client.unwrap();
            let database = self.database.clone().unwrap();
            let config = self.config.clone();
            let wake = self.reconfigured.subscribe();

            Some(tokio::spawn(async move {
                Self::run_watch_loop(watcher, client, database, config, wake).await;
            }))
        } else {
            info!("File watcher not configured, skipping watch task");
            None
        };

        // Spawn download tasks if in local mode (not API mode)
        let (sync_task, download_task, pipeline_task) = match &self.download_mode {
            Some(DownloadMode::Local(_)) => {
                // Clone Arc (cheap) - download manager remains accessible for API hot reload
                if let Some(DownloadMode::Local(dm)) = &self.download_mode {
                    let (_, worker_interval) = loop_intervals(&*self.config.read().await);
                    let sync_interval = self.sync_interval.subscribe();

                    // Clone Arc for the two separate tasks (cheap operation)
                    let dm_sync = dm.clone();
                    let dm_workers = dm.clone();

                    // Spawn sync task (refreshes queue from Put.io)
                    let sync_handle = tokio::spawn(async move {
                        Self::run_sync_loop(dm_sync, sync_interval).await;
                    });

                    // Spawn worker task (processes queue)
                    let worker_handle = tokio::spawn(async move {
                        Self::run_download_loop(dm_workers, worker_interval).await;
                    });

                    // Spawn the pipeline task (feature 039): the Active pipeline gauge
                    let dm_pipeline = dm.clone();
                    let tracker = self.stall_tracker.clone();
                    let config = self.config.clone();
                    let processing = self.pipeline.clone();
                    let pipeline_handle = tokio::spawn(async move {
                        Self::run_pipeline_loop(dm_pipeline, tracker, config, processing).await;
                    });

                    (
                        Some(sync_handle),
                        Some(worker_handle),
                        Some(pipeline_handle),
                    )
                } else {
                    unreachable!()
                }
            }
            Some(DownloadMode::Remote { api_url, .. }) => {
                info!(
                    "Running in API mode - downloads handled by API server at {}",
                    api_url
                );
                (None, None, None)
            }
            None => {
                info!("Download mode not configured, skipping download tasks");
                (None, None, None)
            }
        };

        let cleanup_task = self
            .cleanup
            .clone()
            .map(|cleanup| tokio::spawn(crate::schedule::run_daily(cleanup)));
        let storage_task = self
            .storage
            .clone()
            .map(|storage| tokio::spawn(crate::schedule::run_storage(storage)));
        let doctor_task = self
            .doctor
            .clone()
            .map(|doctor| tokio::spawn(putio_sync_doctor::run_scheduled(doctor)));
        let prune_task = self
            .database
            .clone()
            .map(|db| tokio::spawn(Self::run_release_prune(db)));
        let maintenance_task = self
            .database
            .clone()
            .map(|db| tokio::spawn(Self::run_db_maintenance(db)));
        // Spawn the stall check task (feature 007): flags Put.io transfers whose bytes stop
        let stall_dm = self.get_download_manager();
        let stall_task = self.client.clone().map(|client| {
            let tracker = self.stall_tracker.clone();
            let config = self.config.clone();
            let wake = self.reconfigured.subscribe();
            let database = self.database.clone();
            let owner = self.stalled_owner.clone();
            tokio::spawn(async move {
                Self::run_stall_loop(StallLoop {
                    client,
                    download_manager: stall_dm,
                    tracker,
                    database,
                    owner,
                    config,
                    wake,
                })
                .await;
            })
        });

        info!("Daemon started successfully");
        info!(
            "  - Watch task: {}",
            if watch_task.is_some() {
                "running"
            } else {
                "disabled"
            }
        );
        info!(
            "  - Sync task: {}",
            if sync_task.is_some() {
                "running"
            } else {
                "disabled"
            }
        );
        info!(
            "  - Download workers task: {}",
            if download_task.is_some() {
                "running"
            } else {
                "disabled"
            }
        );
        match (&cleanup_task, &self.cleanup) {
            (Some(_), Some(cleanup)) => {
                let config = cleanup.config();
                info!(
                    "  - Empty-folder cleanup task: running (daily at {}, {})",
                    config.run_at,
                    if config.enabled {
                        "enabled"
                    } else {
                        "currently disabled"
                    }
                );
            }
            _ => info!("  - Empty-folder cleanup task: disabled"),
        }
        match (&storage_task, &self.storage) {
            (Some(_), Some(storage)) => {
                let config = storage.config();
                info!(
                    "  - Put.io storage task: running (automatic free-up {})",
                    if config.auto_free {
                        format!(
                            "daily at {} below {}% free",
                            config.run_at, config.warn_free_percent
                        )
                    } else {
                        "off".to_string()
                    }
                );
            }
            _ => info!("  - Put.io storage task: disabled"),
        }
        match (&doctor_task, &self.doctor) {
            (Some(_), Some(doctor)) => {
                let settings = doctor.settings();
                info!(
                    "  - Doctor task: running (every {} min after a {}s delay, {})",
                    settings.interval().as_secs() / 60,
                    putio_sync_doctor::STARTUP_DELAY.as_secs(),
                    if settings.enabled {
                        "enabled"
                    } else {
                        "currently disabled"
                    }
                );
            }
            _ => info!("  - Doctor task: disabled"),
        }
        info!("Press Ctrl+C to stop");

        // Wait for Ctrl+C or SIGTERM (`docker stop`), or a stop for an update's restart
        tokio::select! {
            signal = wait_for_signal() => signal?,
            () = self.stop.notified() => info!("Received stop request"),
        }

        let tasks: Vec<tokio::task::JoinHandle<()>> = [
            watch_task,
            sync_task,
            download_task,
            pipeline_task,
            cleanup_task,
            storage_task,
            stall_task,
            doctor_task,
            prune_task,
            maintenance_task,
        ]
        .into_iter()
        .flatten()
        .collect();
        self.shutdown_with(tasks).await
    }

    /// Set the Active pipeline gauge every [`PIPELINE_TICK`]
    async fn run_pipeline_loop(
        download_manager: Arc<DownloadManager>,
        tracker: Arc<StallTracker>,
        config: Arc<RwLock<DaemonConfig>>,
        processing: Option<Arc<putio_sync_pipeline::Pipeline>>,
    ) {
        info!(
            tick_secs = PIPELINE_TICK.as_secs(),
            "Active pipeline task started"
        );
        loop {
            // Read each tick: `transfers.finished_retention_hours` follows the config
            let retention_hours = config.read().await.finished_retention_hours;
            let delay = match pipeline_step(
                &download_manager,
                &tracker,
                retention_hours,
                processing.as_deref(),
            )
            .await
            {
                Ok((_, idle)) => next_pipeline_delay(idle),
                Err(e) => {
                    debug!(error = %e, "Active pipeline update failed; keeping the gauge");
                    // The cached list cannot change before it is allowed to age out
                    PIPELINE_IDLE_TICK
                }
            };
            tokio::time::sleep(delay).await;
        }
    }

    /// Delete release checks and reports older than `RELEASE_KEEP_DAYS` (feature 042), at
    /// startup and once a day
    async fn run_release_prune(database: Arc<Database>) {
        let mut tick = tokio::time::interval(Duration::from_secs(24 * 60 * 60));
        loop {
            tick.tick().await;
            match database.releases().prune(RELEASE_KEEP_DAYS).await {
                Ok(0) => {}
                Ok(rows) => info!(rows, "Pruned old release checks and reports"),
                Err(e) => warn!(error = %e, "Failed to prune release checks and reports"),
            }
        }
    }

    /// Prune old rows, optimise the database and checkpoint its WAL once a day, starting
    /// a minute after the daemon does so startup stays quiet
    async fn run_db_maintenance(database: Arc<Database>) {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let mut tick = tokio::time::interval(Duration::from_secs(24 * 60 * 60));
        loop {
            tick.tick().await;
            if let Err(e) = database.run_maintenance().await {
                warn!(error = %e, "Database maintenance failed");
            }
        }
    }

    /// Check the Put.io transfer list for stalls every `interval_secs`. With a local
    /// download manager the list comes from its shared snapshot (at most
    /// [`PIPELINE_MAX_AGE`] old), so this adds no Put.io call of its own. After each
    /// check on a fresh list, the stalled-transfer policy runs (feature 074).
    async fn run_stall_loop(parts: StallLoop) {
        let StallLoop {
            client,
            download_manager,
            tracker,
            database,
            owner,
            config,
            mut wake,
        } = parts;
        let interval_secs = config.read().await.stall_check_interval;
        info!(interval_secs, "Stall check task started");
        let mut first = true;
        loop {
            // The first check comes at once; the interval is read again for each wait
            if !std::mem::take(&mut first) {
                wait_for(&config, &mut wake, |c| c.stall_check_interval, |_| false).await;
            }
            let transfers = match &download_manager {
                Some(dm) => match dm.transfers_snapshot(PIPELINE_MAX_AGE).await {
                    Ok(snapshot) if snapshot.stale => {
                        // Put.io failed: the old list would only repeat old verdicts
                        debug!("Stall check skipped: Put.io is unreachable");
                        continue;
                    }
                    Ok(snapshot) => snapshot.transfers.to_vec(),
                    Err(e) => {
                        warn!(error = %e, "Stall check failed; keeping previous verdicts");
                        continue;
                    }
                },
                None => match client.list_transfers().await {
                    Ok(transfers) => transfers,
                    Err(e) => {
                        warn!(error = %e, "Stall check failed; keeping previous verdicts");
                        continue;
                    }
                },
            };
            // Only a fresh list reaches here: a stale one or an error writes nothing
            let settings = config.read().await.give_up.clone();
            check_and_give_up(
                &*client,
                &transfers,
                &tracker,
                database.as_deref(),
                owner.as_deref(),
                &settings,
                SystemTime::now(),
            )
            .await;
        }
    }

    /// Run the watch loop as an independent async task
    ///
    /// Reads `watch_enabled`, the interval and `delete_after_upload` from the shared
    /// config every cycle, so the config file, a settings save and the watcher
    /// Start/Stop endpoints all reach it without a restart.
    async fn run_watch_loop(
        watcher: Arc<TorrentWatcher>,
        client: Arc<dyn Provider>,
        database: Arc<Database>,
        config: Arc<RwLock<DaemonConfig>>,
        wake: watch::Receiver<u64>,
    ) {
        Self::run_watch_cycles(config, wake, move |delete_after_upload| {
            let (watcher, client, database) = (watcher.clone(), client.clone(), database.clone());
            async move {
                match watcher
                    .scan_once(&*client, delete_after_upload, Some(&database))
                    .await
                {
                    Ok(stats) => {
                        if stats.files_processed + stats.cleaned_up + stats.files_failed > 0 {
                            info!(
                                "Watch scan - found: {}, processed: {}, cleaned up: {}, skipped: {}, failed: {}",
                                stats.files_found,
                                stats.files_processed,
                                stats.cleaned_up,
                                stats.files_skipped,
                                stats.files_failed
                            );
                        } else {
                            debug!("Watch scan - found: {}, nothing to do", stats.files_found);
                        }
                    }
                    Err(e) => {
                        error!("Error scanning watch directories: {}", e);
                    }
                }
            }
        })
        .await;
    }

    /// The watch loop's timing, with the scan itself passed in (it is given
    /// `delete_after_upload`)
    async fn run_watch_cycles<F, Fut>(
        config: Arc<RwLock<DaemonConfig>>,
        mut wake: watch::Receiver<u64>,
        scan: F,
    ) where
        F: Fn(bool) -> Fut,
        Fut: std::future::Future<Output = ()>,
    {
        let interval_secs = config.read().await.watch_interval;
        info!("Watch task started with interval: {}s", interval_secs);
        let mut cycle = 0;

        loop {
            cycle += 1;
            let (enabled, delete_after_upload) = {
                let cfg = config.read().await;
                (cfg.watch_enabled, cfg.delete_after_upload)
            };

            if enabled {
                debug!("Watch task cycle #{}", cycle);
                scan(delete_after_upload).await;
            } else {
                debug!(
                    "Watch task cycle #{} - watcher disabled, skipping scan",
                    cycle
                );
            }

            // Sleep for the interval, which can change meanwhile. Switching the watcher
            // on ends the wait, so it starts at once.
            wait_for(
                &config,
                &mut wake,
                |c| c.watch_interval,
                |c| c.watch_enabled && !enabled,
            )
            .await;
        }
    }

    /// Run the sync loop as an independent async task
    ///
    /// Periodically syncs the file list from Put.io to the download queue, every
    /// `interval_secs` as it stands at the time (`sync.interval_secs` follows the config)
    async fn run_sync_loop(
        download_manager: Arc<DownloadManager>,
        interval_secs: watch::Receiver<u64>,
    ) {
        info!(
            "Put.io sync task started with interval: {}s",
            *interval_secs.borrow()
        );
        download_manager.run_sync_loop_live(interval_secs).await;
    }

    /// Run the download worker loop as an independent async task
    ///
    /// Starts persistent workers that continuously process the download queue.
    /// Workers are dynamically scaled via hot reload when config changes.
    async fn run_download_loop(download_manager: Arc<DownloadManager>, _interval_secs: u64) {
        info!("Starting persistent download workers");

        // Start initial workers based on configuration
        download_manager.start_workers().await;

        // Workers are now persistent and run continuously
        // They will automatically scale up/down when config changes via update_config()
        // Just keep the task alive
        loop {
            tokio::time::sleep(tokio::time::Duration::from_secs(60)).await;

            // Log worker status periodically
            let active_workers = download_manager.active_workers().await;
            debug!("Download workers: {} active", active_workers);
        }
    }

    /// Get the current configuration
    pub async fn get_config(&self) -> DaemonConfig {
        self.config.read().await.clone()
    }

    /// The provider in use (for the API server and the services built on it)
    pub fn get_client(&self) -> Option<Arc<dyn Provider>> {
        self.client.clone()
    }

    /// The Put.io client, when the provider is Put.io: for what only Put.io has (MP4
    /// conversion, its subtitle lookup, the media server's cloud folder, uploads)
    pub fn get_putio(&self) -> Option<Arc<PutioApiClient>> {
        self.putio.clone()
    }

    /// Get the database (for use by API server)
    pub fn get_database(&self) -> Option<Arc<Database>> {
        self.database.clone()
    }

    /// Get the download manager if in local mode (for use by API server)
    pub fn get_download_manager(&self) -> Option<Arc<DownloadManager>> {
        match &self.download_mode {
            Some(DownloadMode::Local(dm)) => Some(dm.clone()),
            _ => None,
        }
    }

    /// Get the file watcher (for use by API server hot reload)
    pub fn get_file_watcher(&self) -> Option<Arc<TorrentWatcher>> {
        self.file_watcher.clone()
    }

    /// Update the watch_enabled setting (for use by API server)
    pub async fn set_watch_enabled(&self, enabled: bool) {
        let mut config = self.config.write().await;
        config.watch_enabled = enabled;
        info!("Watch enabled updated to: {}", enabled);
    }

    /// Get the current watch_enabled state
    pub async fn is_watch_enabled(&self) -> bool {
        self.config.read().await.watch_enabled
    }

    /// The stalled-transfer tracker the API reads (feature 007)
    pub fn stall_tracker(&self) -> Arc<StallTracker> {
        self.stall_tracker.clone()
    }

    /// Get the daemon config (for use by API server)
    pub fn get_daemon_config(&self) -> Arc<RwLock<DaemonConfig>> {
        self.config.clone()
    }

    /// Shutdown the daemon gracefully: stop running downloads (their partials and queue
    /// rows are kept) and wait up to [`SHUTDOWN_DEADLINE`] for the workers, then close
    /// the database after a WAL checkpoint. [`Self::start`] does this when it is stopped.
    pub async fn shutdown(&mut self) -> DaemonResult<()> {
        self.shutdown_with(Vec::new()).await
    }

    /// [`Self::shutdown`], after ending the background `tasks` that would otherwise queue
    /// new work
    async fn shutdown_with(&self, tasks: Vec<tokio::task::JoinHandle<()>>) -> DaemonResult<()> {
        info!("Daemon shutting down...");
        for task in &tasks {
            task.abort();
        }

        if let Some(media_server) = &self.media_server {
            media_server.stop().await;
        }

        if let Some(DownloadMode::Local(dm)) = &self.download_mode {
            stop_downloads(dm, self.database.as_deref(), SHUTDOWN_DEADLINE).await;
        }

        // Let the aborted tasks drop what they hold before the pool closes
        for task in tasks {
            let _ = task.await;
        }
        if let Some(db) = &self.database {
            db.shutdown().await;
        }

        info!("Daemon shutdown complete");
        Ok(())
    }
}

/// Wait for Ctrl+C, or SIGTERM on Unix (what `docker stop` sends)
/// Wait out one interval: `interval` of the daemon's config, counted from now and read
/// again whenever `wake` says the config changed (a shorter interval can end the wait at
/// once). Also ends early when `early` says so after a change.
async fn wait_for(
    config: &RwLock<DaemonConfig>,
    wake: &mut watch::Receiver<u64>,
    interval: impl Fn(&DaemonConfig) -> u64,
    early: impl Fn(&DaemonConfig) -> bool,
) {
    let started = tokio::time::Instant::now();
    loop {
        let wait = Duration::from_secs(interval(&*config.read().await).max(1));
        tokio::select! {
            () = tokio::time::sleep_until(started + wait) => return,
            changed = wake.changed() => {
                if changed.is_err() {
                    // Nobody can change the settings any more: wait the rest out
                    tokio::time::sleep_until(started + wait).await;
                    return;
                }
                if early(&*config.read().await) {
                    return;
                }
            }
        }
    }
}

async fn wait_for_signal() -> DaemonResult<()> {
    let ctrl_c = async {
        tokio::signal::ctrl_c().await.map_err(|e| {
            crate::error::DaemonError::InternalError(format!("Failed to listen for Ctrl+C: {}", e))
        })
    };

    #[cfg(unix)]
    let terminate = async {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .map_err(|e| {
                crate::error::DaemonError::InternalError(format!(
                    "Failed to listen for SIGTERM: {}",
                    e
                ))
            })?;
        term.recv().await;
        Ok::<(), crate::error::DaemonError>(())
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<DaemonResult<()>>();

    tokio::select! {
        result = ctrl_c => {
            info!("Received Ctrl+C");
            result
        }
        result = terminate => {
            info!("Received SIGTERM");
            result
        }
    }
}

/// Stop the running downloads and shut the workers down, giving up after `deadline`.
/// Running rows go back to `pending` and keep their partials, so the next start resumes
/// them. Workers shut down one after another and a freed one may claim the next file, so
/// the stop is repeated until they are gone.
async fn stop_downloads(dm: &Arc<DownloadManager>, db: Option<&Database>, deadline: Duration) {
    let stopper = async {
        loop {
            if let Some(db) = db {
                match db.queue().get_downloading().await {
                    Ok(running) => {
                        let ids: Vec<RemoteId> =
                            running.iter().map(|item| item.file_id.clone()).collect();
                        match db.queue().unclaim_files(&ids).await {
                            Ok(requeued) => {
                                dm.stop_files(&requeued).await;
                            }
                            Err(e) => warn!(error = %e, "Could not requeue running downloads"),
                        }
                    }
                    Err(e) => warn!(error = %e, "Could not list running downloads"),
                }
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    };
    tokio::select! {
        () = dm.shutdown_all_workers() => {}
        () = stopper => {}
        () = tokio::time::sleep(deadline) => {
            warn!(
                deadline_secs = deadline.as_secs(),
                "Download workers did not stop in time; unfinished files resume at the next start"
            );
        }
    }
}

/// One pipeline update: build the Active pipeline from a Put.io list at most
/// [`PIPELINE_MAX_AGE`] old, set `putio_sync_pipeline_items`, and record Recently finished
pub async fn pipeline_tick(
    download_manager: &DownloadManager,
    tracker: &StallTracker,
    retention_hours: u64,
) -> DownloadResult<Counts> {
    pipeline_tick_with(download_manager, tracker, retention_hours, None).await
}

/// [`pipeline_tick`], then hand the same list to the processing pipeline (feature 038),
/// which follows items through their steps
pub async fn pipeline_tick_with(
    download_manager: &DownloadManager,
    tracker: &StallTracker,
    retention_hours: u64,
    processing: Option<&putio_sync_pipeline::Pipeline>,
) -> DownloadResult<Counts> {
    pipeline_step(download_manager, tracker, retention_hours, processing)
        .await
        .map(|(counts, _)| counts)
}

/// The delay before the next pipeline tick: [`PIPELINE_TICK`] while there is activity,
/// [`PIPELINE_IDLE_TICK`] when there is none
fn next_pipeline_delay(idle: bool) -> Duration {
    if idle {
        PIPELINE_IDLE_TICK
    } else {
        PIPELINE_TICK
    }
}

/// [`pipeline_tick_with`], also saying whether the pipeline is idle: no transfer on Put.io
/// and nothing queued or running locally
async fn pipeline_step(
    download_manager: &DownloadManager,
    tracker: &StallTracker,
    retention_hours: u64,
    processing: Option<&putio_sync_pipeline::Pipeline>,
) -> DownloadResult<(Counts, bool)> {
    let pipeline = download_manager
        .pipeline(PIPELINE_MAX_AGE, tracker, retention_hours)
        .await?;
    for (stage, state, n) in pipeline_gauges(&pipeline.counts) {
        putio_sync_telemetry::pipeline::set_items(stage, state, n);
    }
    putio_sync_telemetry::pipeline::set_nas_paused(download_manager.nas_paused().await);
    // Same list as above: it is inside the cache age, so this asks Put.io for nothing
    download_manager
        .release_stale_holds(PIPELINE_MAX_AGE)
        .await?;
    // Items that left the list since the last tick go to Recently finished (R6, R12)
    download_manager
        .record_finished(&pipeline, retention_hours)
        .await?;
    if let Some(processing) = processing {
        processing.on_tick(&pipeline).await;
        // Put.io deletes held back for the Subtitles stage go once it has ended (feature 025)
        let ready = processing.releasable_deletes().await;
        if !ready.is_empty() {
            let done = download_manager.delete_remote(&ready).await;
            processing.mark_deleted(&done.deleted).await;
            processing.mark_deleted(&done.refused).await;
        }
    }
    Ok((pipeline.counts, pipeline.items.is_empty()))
}

/// Every `(stage, state)` gauge value of `counts`, zeros included
fn pipeline_gauges(counts: &Counts) -> Vec<(PipelineStage, PipelineState, usize)> {
    let (p, n) = (&counts.putio, &counts.nas);
    vec![
        (PipelineStage::Putio, PipelineState::Queued, p.queued),
        (
            PipelineStage::Putio,
            PipelineState::Downloading,
            p.downloading,
        ),
        (PipelineStage::Putio, PipelineState::Stalled, p.stalled),
        (PipelineStage::Putio, PipelineState::Finishing, p.finishing),
        (PipelineStage::Putio, PipelineState::Error, p.error),
        (
            PipelineStage::Nas,
            PipelineState::WaitingForSync,
            n.waiting_for_sync,
        ),
        (PipelineStage::Nas, PipelineState::Queued, n.queued),
        (
            PipelineStage::Nas,
            PipelineState::Downloading,
            n.downloading,
        ),
        (PipelineStage::Nas, PipelineState::Paused, n.paused),
        (PipelineStage::Nas, PipelineState::Failed, n.failed),
    ]
}

/// Seed `tracker` with the records kept in `transfer_stalls` (feature 074). A read error
/// is logged, and the clocks start again as before.
pub async fn restore_stalls(db: &Database, tracker: &StallTracker) {
    match db.stalls().all().await {
        Ok(rows) => {
            let count = rows.len();
            tracker.restore(rows.into_iter().map(core_stall_row).collect());
            if count > 0 {
                debug!(count, "Stall records restored");
            }
        }
        Err(e) => warn!(error = %e, "Could not read stall records; stall ages start again"),
    }
}

/// Write what changed in `tracker` since the last save to `transfer_stalls` (feature
/// 074). A write error is logged; the next change of that transfer writes it again.
pub async fn save_stalls(db: &Database, tracker: &StallTracker) {
    let stalls = db.stalls();
    for change in tracker.drain_changes() {
        let (id, result) = match change {
            StallChange::Upsert(row) => {
                let row = db_stall_row(row);
                (row.transfer_id.clone(), stalls.upsert(&row).await)
            }
            StallChange::Delete(id) => {
                let result = stalls.delete(&id).await;
                (id, result)
            }
        };
        if let Err(e) = result {
            warn!(transfer_id = id.log(), error = %e, "Could not save stall record");
        }
    }
}

/// What the stall check task runs on
struct StallLoop {
    client: Arc<dyn Provider>,
    download_manager: Option<Arc<DownloadManager>>,
    tracker: Arc<StallTracker>,
    database: Option<Arc<Database>>,
    owner: Option<Arc<dyn StalledOwner>>,
    config: Arc<RwLock<DaemonConfig>>,
    wake: watch::Receiver<u64>,
}

/// One stall check on a fresh transfer list: update `tracker`, save it, run the
/// stalled-transfer policy (feature 074), and save what the policy recorded.
pub async fn check_and_give_up(
    provider: &dyn Provider,
    transfers: &[putio_sync_client::Transfer],
    tracker: &StallTracker,
    database: Option<&Database>,
    owner: Option<&dyn StalledOwner>,
    settings: &GiveUpSettings,
    now: SystemTime,
) {
    observe_stalls(transfers, tracker, now);
    if let Some(db) = database {
        save_stalls(db, tracker).await;
    }
    if crate::give_up::apply_policy(provider, tracker, owner, settings, transfers, now).await > 0 {
        if let Some(db) = database {
            save_stalls(db, tracker).await;
        }
    }
}

/// A `transfer_stalls` row as the tracker takes it. Core cannot see the db crate, so
/// the daemon converts between the two.
fn core_stall_row(row: putio_sync_db::StallRow) -> putio_sync_core::stall::StallRow {
    putio_sync_core::stall::StallRow {
        transfer_id: row.transfer_id,
        hash: row.hash,
        downloaded: row.downloaded,
        changed_at: row.changed_at,
        stalled: row.stalled,
        reason: row.reason,
        readds: row.readds,
        keep_waiting: row.keep_waiting,
        action: row.action,
        acted_at: row.acted_at,
    }
}

/// [`core_stall_row`] the other way
fn db_stall_row(row: putio_sync_core::stall::StallRow) -> putio_sync_db::StallRow {
    putio_sync_db::StallRow {
        transfer_id: row.transfer_id,
        hash: row.hash,
        downloaded: row.downloaded,
        changed_at: row.changed_at,
        stalled: row.stalled,
        reason: row.reason,
        readds: row.readds,
        keep_waiting: row.keep_waiting,
        action: row.action,
        acted_at: row.acted_at,
    }
}

/// One stall check: fetch the transfer list, update `tracker` as of `now` and the
/// `putio_sync_transfers_stalled` gauge. On a Put.io error nothing changes.
pub async fn check_stalls(
    client: &dyn Provider,
    tracker: &StallTracker,
    now: SystemTime,
) -> putio_sync_client::error::ClientResult<usize> {
    let transfers = client.list_transfers().await?;
    Ok(observe_stalls(&transfers, tracker, now))
}

/// [`check_stalls`] for a transfer list already fetched
pub fn observe_stalls(
    transfers: &[putio_sync_client::models::Transfer],
    tracker: &StallTracker,
    now: SystemTime,
) -> usize {
    let stalled = tracker.observe(transfers, now);
    putio_sync_telemetry::transfers::set_stalled(stalled);
    for transfer in transfers {
        if let Some(stall) = tracker.get(transfer.id.clone()) {
            let stalled_for_secs = now
                .duration_since(stall.since)
                .unwrap_or(Duration::ZERO)
                .as_secs();
            if tracker.first_report(transfer.id.clone()) {
                warn!(
                    transfer_id = transfer.id.log(),
                    name = %transfer.name,
                    reason = %stall.reason.label(),
                    stalled_for_secs,
                    "Transfer stalled"
                );
            } else {
                debug!(
                    transfer_id = transfer.id.log(),
                    name = %transfer.name,
                    reason = %stall.reason.label(),
                    stalled_for_secs,
                    "Transfer still stalled"
                );
            }
        }
    }
    stalled
}

#[cfg(test)]
mod tests {
    use super::*;

    fn downloading(id: i64, downloaded: i64) -> serde_json::Value {
        serde_json::json!({
            "id": id, "name": "Ubuntu ISO", "status": "DOWNLOADING",
            "downloaded": downloaded, "availability": 92, "peers_sending_to_us": 0,
            "percent_done": 97, "created_at": "2026-10-26T10:00:00Z", "save_parent_id": 0,
            "estimated_time": null, "seconds_seeding": null, "error_message": null,
            "finished_at": null, "file_id": null
        })
    }

    async fn mock_list(
        server: &mut mockito::Server,
        transfers: serde_json::Value,
    ) -> mockito::Mock {
        server
            .mock("GET", "/transfers/list")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(serde_json::json!({ "status": "OK", "transfers": transfers }).to_string())
            .create_async()
            .await
    }

    /// An idle pipeline backs off to the cache age and returns to the fast tick on activity
    #[test]
    fn pipeline_tick_backs_off_when_idle() {
        assert_eq!(next_pipeline_delay(true), PIPELINE_IDLE_TICK);
        assert_eq!(next_pipeline_delay(false), PIPELINE_TICK);
        assert!(PIPELINE_IDLE_TICK > PIPELINE_TICK);
    }

    /// A tick with no transfers and nothing queued is idle; a listed transfer is not
    #[tokio::test]
    async fn pipeline_step_reports_idle_only_without_activity() {
        let mut server = mockito::Server::new_async().await;
        let empty = mock_list(&mut server, serde_json::json!([])).await;
        let (_dir, manager, _db) = pipeline_manager(&server).await;
        let tracker = StallTracker::new(Duration::from_secs(3600));
        let (_, idle) = pipeline_step(&manager, &tracker, 24, None).await.unwrap();
        assert!(idle);
        empty.remove_async().await;

        let _busy = mock_list(&mut server, serde_json::json!([downloading(5, 970)])).await;
        let (_dir, manager, _db) = pipeline_manager(&server).await;
        let (_, idle) = pipeline_step(&manager, &tracker, 24, None).await.unwrap();
        assert!(!idle);
    }

    /// The stall loop reads the manager's shared snapshot: one Put.io call serves both
    #[tokio::test]
    async fn stalls_are_observed_from_the_shared_snapshot() {
        let mut server = mockito::Server::new_async().await;
        let list = server
            .mock("GET", "/transfers/list")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({ "status": "OK", "transfers": [downloading(5, 970)] })
                    .to_string(),
            )
            .expect(1)
            .create_async()
            .await;
        let (_dir, manager, _db) = pipeline_manager(&server).await;
        let tracker = StallTracker::new(Duration::from_secs(3600));
        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        let snapshot = manager.transfers_snapshot(PIPELINE_MAX_AGE).await.unwrap();
        observe_stalls(&snapshot.transfers, &tracker, SystemTime::now());
        list.assert_async().await;
    }

    /// Shutdown checkpoints and closes the database
    #[tokio::test]
    async fn shutdown_closes_the_database() {
        let dir = tempfile::tempdir().unwrap();
        let mut daemon = PutioDaemon::new(DaemonConfig {
            oauth_token: "t".to_string(),
            database_path: Some(dir.path().join("d.db")),
            download: DownloadConfig {
                target_directory: dir.path().to_path_buf(),
                ..DownloadConfig::default()
            },
            ..DaemonConfig::default()
        });
        daemon.initialize().await.unwrap();
        let db = daemon.get_database().unwrap();
        assert!(!db.pool().is_closed());
        daemon.shutdown().await.unwrap();
        assert!(db.pool().is_closed());
    }

    /// FR-001..FR-004: a downloading transfer whose bytes do not move is flagged once the
    /// threshold passes, with the availability reason
    #[test]
    fn stall_rows_convert_both_ways_unchanged() {
        let row = putio_sync_core::stall::StallRow {
            transfer_id: "rd:ABC".parse().unwrap(),
            hash: Some("0123456789abcdef0123456789abcdef01234567".into()),
            downloaded: 970,
            changed_at: 1_800_000_000,
            stalled: true,
            reason: Some("availability:0".into()),
            readds: 2,
            keep_waiting: true,
            action: Some("failed:readd".into()),
            acted_at: Some(1_800_003_600),
        };
        assert_eq!(core_stall_row(db_stall_row(row.clone())), row);
    }

    #[tokio::test]
    async fn check_stalls_flags_a_frozen_transfer() {
        let mut server = mockito::Server::new_async().await;
        let _list = mock_list(&mut server, serde_json::json!([downloading(5, 970)])).await;
        let client = PutioApiClient::with_base_url("t".to_string(), server.url());
        let tracker = StallTracker::new(Duration::from_secs(6 * 3600));
        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);

        assert_eq!(check_stalls(&client, &tracker, t0).await.unwrap(), 0);
        let later = t0 + Duration::from_secs(6 * 3600 + 600);
        assert_eq!(check_stalls(&client, &tracker, later).await.unwrap(), 1);
        let stall = tracker.get(5).unwrap();
        assert_eq!(stall.since, t0);
        assert_eq!(stall.reason.label(), "availability 92%");
    }

    /// Put.io failing keeps the previous verdicts (spec edge case)
    #[tokio::test]
    async fn check_stalls_keeps_state_when_putio_fails() {
        let mut server = mockito::Server::new_async().await;
        let list = mock_list(&mut server, serde_json::json!([downloading(5, 970)])).await;
        let client = PutioApiClient::with_base_url("t".to_string(), server.url());
        let tracker = StallTracker::new(Duration::from_secs(3600));
        let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        check_stalls(&client, &tracker, t0).await.unwrap();
        check_stalls(&client, &tracker, t0 + Duration::from_secs(7200))
            .await
            .unwrap();
        assert_eq!(tracker.stalled_count(), 1);

        list.remove_async().await;
        let _broken = server
            .mock("GET", "/transfers/list")
            .with_status(400)
            .with_header("content-type", "application/json")
            .with_body(r#"{"status":"ERROR","error_type":"BadRequest","error_message":"nope"}"#)
            .create_async()
            .await;
        assert!(
            check_stalls(&client, &tracker, t0 + Duration::from_secs(9000))
                .await
                .is_err()
        );
        assert_eq!(tracker.stalled_count(), 1);
    }

    async fn pipeline_manager(
        server: &mockito::Server,
    ) -> (tempfile::TempDir, DownloadManager, Arc<Database>) {
        let dir = tempfile::tempdir().unwrap();
        let db = Arc::new(
            Database::new(dir.path().join(".putiosync.db"))
                .await
                .unwrap(),
        );
        let client = Arc::new(PutioApiClient::with_base_url("t".to_string(), server.url()));
        let config = DownloadConfig {
            target_directory: dir.path().to_path_buf(),
            ..DownloadConfig::default()
        };
        (dir, DownloadManager::new(client, db.clone(), config), db)
    }

    /// FR-028, SC-006: with no page open, a minute of loop ticks asks Put.io once
    #[tokio::test]
    async fn pipeline_ticks_ask_putio_once_per_minute_with_no_viewer() {
        let mut server = mockito::Server::new_async().await;
        let list = server
            .mock("GET", "/transfers/list")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({ "status": "OK", "transfers": [downloading(5, 970)] })
                    .to_string(),
            )
            .expect(1)
            .create_async()
            .await;
        let (_dir, manager, _db) = pipeline_manager(&server).await;
        let tracker = StallTracker::new(Duration::from_secs(3600));

        let ticks = PIPELINE_MAX_AGE.as_secs() / PIPELINE_TICK.as_secs();
        assert_eq!(ticks, 6);
        for _ in 0..ticks {
            let counts = pipeline_tick(&manager, &tracker, 24).await.unwrap();
            assert_eq!(counts.putio.downloading, 1);
        }
        list.assert_async().await;
    }

    /// FR-028, SC-006: three tabs polling every 5 s beside the loop share one Put.io
    /// call per page window
    #[tokio::test]
    async fn open_pages_and_the_loop_share_one_putio_call() {
        let mut server = mockito::Server::new_async().await;
        let list = server
            .mock("GET", "/transfers/list")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                serde_json::json!({ "status": "OK", "transfers": [downloading(5, 970)] })
                    .to_string(),
            )
            .expect(1)
            .create_async()
            .await;
        let (_dir, manager, _db) = pipeline_manager(&server).await;
        let tracker = StallTracker::new(Duration::from_secs(3600));

        // One 10 s window: a loop tick, and each of three tabs polls twice
        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        for _poll in 0..2 {
            for _tab in 0..3 {
                manager
                    .pipeline(Duration::from_secs(10), &tracker, 24)
                    .await
                    .unwrap();
            }
        }
        list.assert_async().await;
    }

    /// R9: a hold is cleared when its transfer is in error or gone from Put.io; a hold on
    /// a live transfer stays
    #[tokio::test]
    async fn pipeline_tick_releases_holds_of_failed_and_gone_transfers() {
        let mut server = mockito::Server::new_async().await;
        let mut failed = downloading(6, 0);
        failed["status"] = "ERROR".into();
        failed["error_message"] = "tracker gone".into();
        mock_list(
            &mut server,
            serde_json::json!([downloading(5, 970), failed]),
        )
        .await;
        let (_dir, manager, db) = pipeline_manager(&server).await;
        for id in [5, 6, 7] {
            db.holds().add(id, "Held").await.unwrap();
        }
        let tracker = StallTracker::new(Duration::from_secs(3600));

        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        let left: Vec<i64> = db
            .holds()
            .list()
            .await
            .unwrap()
            .into_iter()
            .filter_map(|h| h.transfer_id.number())
            .collect();
        assert_eq!(left, vec![5]);
    }

    /// With Put.io down the list is the last known one, so no hold is judged gone
    #[tokio::test]
    async fn pipeline_tick_keeps_holds_while_putio_is_unreachable() {
        let mut server = mockito::Server::new_async().await;
        let list = mock_list(&mut server, serde_json::json!([downloading(5, 970)])).await;
        let (_dir, manager, db) = pipeline_manager(&server).await;
        db.holds().add(5, "Held").await.unwrap();
        db.holds().add(7, "Held").await.unwrap();
        let tracker = StallTracker::new(Duration::from_secs(3600));
        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        // Put.io fails from now on; the next snapshot is stale
        list.remove_async().await;
        let _down = server
            .mock("GET", "/transfers/list")
            .with_status(400)
            .with_body(r#"{"status":"ERROR","error_type":"Down","error_message":"down"}"#)
            .create_async()
            .await;
        manager.transfers_snapshot(Duration::ZERO).await.unwrap();
        db.holds().add(8, "Held").await.unwrap();

        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        assert_eq!(db.holds().list().await.unwrap().len(), 2);
    }

    // --- Recently finished (feature 039, US6, R6, R12) ---

    fn transfer(id: i64, status: &str, finished: Option<&str>) -> serde_json::Value {
        serde_json::json!({
            "id": id, "name": format!("Show {id}"), "status": status, "size": 300,
            "downloaded": 300, "percent_done": 100, "created_at": "2026-10-26T10:00:00",
            "finished_at": finished, "save_parent_id": 0, "file_id": 50 + id,
            "error_message": if status == "ERROR" { Some("tracker gone") } else { None }
        })
    }

    /// Replace the mocked Put.io list
    async fn set_list(
        server: &mut mockito::Server,
        old: Option<mockito::Mock>,
        transfers: serde_json::Value,
    ) -> mockito::Mock {
        if let Some(old) = old {
            old.remove_async().await;
        }
        mock_list(server, transfers).await
    }

    fn recent(hours: i64) -> String {
        (chrono::Utc::now() - chrono::Duration::hours(hours))
            .format("%Y-%m-%dT%H:%M:%S")
            .to_string()
    }

    /// Queue a file of `transfer_id`, as the sync does
    async fn queue_file(db: &Database, file_id: i64, transfer_id: i64) {
        db.queue()
            .add(
                file_id,
                &format!("e{file_id}.mkv"),
                100,
                "http://x",
                &format!("Show {transfer_id}"),
                0,
                putio_sync_db::models::QueueStatus::Pending,
            )
            .await
            .unwrap();
        db.sources()
            .record(
                file_id,
                &putio_sync_db::models::DownloadSource {
                    transfer_id: Some(transfer_id.into()),
                    source_type: None,
                    tracker_host: None,
                    is_private: false,
                    origin: putio_sync_db::models::Origin::Putio,
                    watch_folder: None,
                    putio_folder: None,
                },
            )
            .await
            .unwrap();
    }

    /// The file finishes: its queue row goes and a completed download is recorded
    async fn finish_file(db: &Database, file_id: i64) {
        db.queue().remove(file_id).await.unwrap();
        db.downloads()
            .insert(
                file_id,
                &format!("e{file_id}.mkv"),
                100,
                "/x",
                putio_sync_db::models::DownloadStatus::Completed,
            )
            .await
            .unwrap();
    }

    async fn rows(db: &Database) -> Vec<putio_sync_db::pipeline::FinishedRow> {
        db.finished().list().await.unwrap()
    }

    #[tokio::test]
    async fn the_first_transition_to_done_writes_one_done_row() {
        let mut server = mockito::Server::new_async().await;
        let finished = recent(2);
        let list = set_list(
            &mut server,
            None,
            serde_json::json!([transfer(1, "COMPLETED", Some(&finished))]),
        )
        .await;
        let (_dir, manager, db) = pipeline_manager(&server).await;
        let tracker = StallTracker::new(Duration::from_secs(3600));
        queue_file(&db, 101, 1).await;
        queue_file(&db, 102, 1).await;

        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        assert!(rows(&db).await.is_empty(), "still downloading");
        finish_file(&db, 101).await;
        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        assert!(rows(&db).await.is_empty(), "one file is left");
        finish_file(&db, 102).await;
        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        drop(list);

        let rows = rows(&db).await;
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.key, "transfer:1");
        assert_eq!(row.name, "Show 1");
        assert_eq!(row.outcome, putio_sync_db::pipeline::FinishedOutcome::Done);
        assert_eq!(row.reason, None);
        assert_eq!(row.size, 200);
        assert_eq!(row.added_at.as_deref(), Some("2026-10-26 10:00:00"));
        assert_eq!(row.putio_done_at, Some(finished.replace('T', " ")));
        assert!(row.queued_at.is_some());
        assert!(row.done_at.len() == 19 && !row.done_at.contains('T'));
    }

    #[tokio::test]
    async fn a_retryable_failure_writes_nothing_and_a_gone_error_writes_failed() {
        let mut server = mockito::Server::new_async().await;
        let list = set_list(
            &mut server,
            None,
            serde_json::json!([
                transfer(1, "ERROR", None),
                transfer(2, "COMPLETED", Some(&recent(1)))
            ]),
        )
        .await;
        let (_dir, manager, db) = pipeline_manager(&server).await;
        let tracker = StallTracker::new(Duration::from_secs(3600));
        // Transfer 2 has a failed file: it can be retried from the Queue page
        queue_file(&db, 201, 2).await;
        db.queue()
            .update_status(201, putio_sync_db::models::QueueStatus::Failed)
            .await
            .unwrap();

        for _ in 0..3 {
            pipeline_tick(&manager, &tracker, 24).await.unwrap();
        }
        assert!(rows(&db).await.is_empty(), "both can still be retried");

        // The error transfer is cleared from Put.io
        let list = set_list(
            &mut server,
            Some(list),
            serde_json::json!([transfer(2, "COMPLETED", Some(&recent(1)))]),
        )
        .await;
        manager.transfers_snapshot(Duration::ZERO).await.unwrap();
        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        drop(list);

        let rows = rows(&db).await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key, "transfer:1");
        assert_eq!(
            rows[0].outcome,
            putio_sync_db::pipeline::FinishedOutcome::Failed
        );
        assert_eq!(rows[0].reason.as_deref(), Some("tracker gone"));
        assert!(rows[0].putio_done_at.is_none(), "the transfer is gone");
    }

    /// FR-002, R5: failed files the operator skipped end the item
    #[tokio::test]
    async fn skipped_failed_files_end_an_item_as_done_or_failed() {
        let mut server = mockito::Server::new_async().await;
        let _list = set_list(
            &mut server,
            None,
            serde_json::json!([
                transfer(1, "COMPLETED", Some(&recent(1))),
                transfer(2, "COMPLETED", Some(&recent(1)))
            ]),
        )
        .await;
        let (_dir, manager, db) = pipeline_manager(&server).await;
        let tracker = StallTracker::new(Duration::from_secs(3600));
        // Transfer 1: one file done and one failed; transfer 2: its only file failed
        queue_file(&db, 101, 1).await;
        queue_file(&db, 102, 1).await;
        queue_file(&db, 201, 2).await;
        finish_file(&db, 101).await;
        for id in [102, 201] {
            db.queue()
                .update_status(id, putio_sync_db::models::QueueStatus::Failed)
                .await
                .unwrap();
        }
        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        assert!(rows(&db).await.is_empty());

        // The operator skips the failed files: the queue rows go, no download exists
        db.queue().remove(102).await.unwrap();
        db.queue().remove(201).await.unwrap();
        pipeline_tick(&manager, &tracker, 24).await.unwrap();

        let rows = rows(&db).await;
        let by_key = |key: &str| rows.iter().find(|r| r.key == key).unwrap();
        let one = by_key("transfer:1");
        assert_eq!(one.outcome, putio_sync_db::pipeline::FinishedOutcome::Done);
        assert_eq!(one.reason.as_deref(), Some("1 file skipped"));
        let two = by_key("transfer:2");
        assert_eq!(
            two.outcome,
            putio_sync_db::pipeline::FinishedOutcome::Failed
        );
        assert_eq!(two.reason.as_deref(), Some("nothing downloaded"));
    }

    #[tokio::test]
    async fn a_later_write_replaces_the_row_and_old_rows_are_pruned() {
        let mut server = mockito::Server::new_async().await;
        let _list = set_list(&mut server, None, serde_json::json!([])).await;
        let (_dir, manager, db) = pipeline_manager(&server).await;
        let tracker = StallTracker::new(Duration::from_secs(3600));
        let row = |key: &str, name: &str, done_at: &str| putio_sync_db::pipeline::FinishedRow {
            key: key.to_string(),
            name: name.to_string(),
            size: 1,
            outcome: putio_sync_db::pipeline::FinishedOutcome::Done,
            reason: None,
            added_at: None,
            putio_done_at: None,
            queued_at: None,
            done_at: done_at.to_string(),
        };
        let fresh = recent(1).replace('T', " ");
        let old = recent(30).replace('T', " ");
        db.finished()
            .upsert(&row("transfer:1", "First", &fresh))
            .await
            .unwrap();
        db.finished()
            .upsert(&row("transfer:1", "Second", &fresh))
            .await
            .unwrap();
        db.finished()
            .upsert(&row("transfer:2", "Old", &old))
            .await
            .unwrap();

        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        let rows = rows(&db).await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "Second");
        // The retention is the setting, not a constant
        pipeline_tick(&manager, &tracker, 0).await.unwrap();
        assert!(self::rows(&db).await.is_empty());
    }

    /// R6: the first tick after a restart writes only what finished within the retention
    /// period, and a pruned row does not come back
    #[tokio::test]
    async fn the_first_tick_after_a_restart_writes_only_recent_completions() {
        let mut server = mockito::Server::new_async().await;
        let _list = set_list(
            &mut server,
            None,
            serde_json::json!([
                transfer(1, "COMPLETED", Some(&recent(80))),
                transfer(2, "COMPLETED", Some(&recent(2))),
                transfer(3, "COMPLETED", Some(&recent(1)))
            ]),
        )
        .await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".putiosync.db");
        let open = || async {
            let db = Arc::new(Database::new(path.clone()).await.unwrap());
            let client = Arc::new(PutioApiClient::with_base_url("t".to_string(), server.url()));
            let config = DownloadConfig {
                target_directory: dir.path().to_path_buf(),
                ..DownloadConfig::default()
            };
            (DownloadManager::new(client, db.clone(), config), db)
        };
        let tracker = StallTracker::new(Duration::from_secs(3600));
        let (manager, db) = open().await;
        for (file, transfer) in [(101, 1), (201, 2), (301, 3)] {
            queue_file(&db, file, transfer).await;
            finish_file(&db, file).await;
        }
        // Transfer 1 finished three days ago; transfer 3 already has a row
        sqlx::query(
            "UPDATE downloads SET downloaded_at = datetime('now', '-72 hours') WHERE file_id = 101",
        )
        .execute(db.pool())
        .await
        .unwrap();
        sqlx::query(
            "UPDATE downloads SET downloaded_at = datetime('now', '-1 hours') WHERE file_id = 201",
        )
        .execute(db.pool())
        .await
        .unwrap();
        let existing = putio_sync_db::pipeline::FinishedRow {
            key: "transfer:3".to_string(),
            name: "Already".to_string(),
            size: 1,
            outcome: putio_sync_db::pipeline::FinishedOutcome::Done,
            reason: None,
            added_at: None,
            putio_done_at: None,
            queued_at: None,
            done_at: recent(1).replace('T', " "),
        };
        db.finished().upsert(&existing).await.unwrap();

        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        let keys = |rows: &[putio_sync_db::pipeline::FinishedRow]| {
            let mut keys: Vec<String> = rows.iter().map(|r| r.key.clone()).collect();
            keys.sort();
            keys
        };
        assert_eq!(keys(&rows(&db).await), vec!["transfer:2", "transfer:3"]);
        assert_eq!(
            rows(&db)
                .await
                .iter()
                .find(|r| r.key == "transfer:3")
                .unwrap()
                .name,
            "Already"
        );

        // FR-026: the rows survive a restart, which writes nothing more
        drop((manager, db));
        let (manager, db) = open().await;
        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        assert_eq!(keys(&rows(&db).await), vec!["transfer:2", "transfer:3"]);

        // Pruned (retention 0 here), a row is not written again by later ticks
        sqlx::query("UPDATE pipeline_finished SET done_at = datetime('now', '-30 hours')")
            .execute(db.pool())
            .await
            .unwrap();
        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        assert!(rows(&db).await.is_empty());
    }

    /// R6: a finished transfer whose files a rule blocked is recorded once
    #[tokio::test]
    async fn a_transfer_with_every_file_blocked_is_recorded_once() {
        let mut server = mockito::Server::new_async().await;
        let finished = recent(2);
        let _list = set_list(
            &mut server,
            None,
            serde_json::json!([
                transfer(1, "COMPLETED", Some(&finished)),
                transfer(2, "COMPLETED", Some(&recent(90)))
            ]),
        )
        .await;
        let (_dir, manager, db) = pipeline_manager(&server).await;
        let tracker = StallTracker::new(Duration::from_secs(3600));
        for (file_id, name, folder) in [
            (11, "a.exe", "Show 1"),
            (12, "b.EXE", "Show 1/extras"),
            (13, "c.scr", "Show 1"),
            (21, "d.exe", "Show 2"),
        ] {
            db.rule_decisions()
                .record(
                    file_id,
                    name,
                    folder,
                    putio_sync_telemetry::RuleDecision::Blocked,
                    "blocked extension",
                    None,
                )
                .await
                .unwrap();
        }
        // A sync ran after both transfers finished, so neither is waiting for the next
        // one (it finds nothing). Past the first tick, so this is not the restart case.
        let _files = server
            .mock("GET", "/files/list?parent_id=0")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                r#"{"files":[],"parent":{"id":0,"name":"Root","size":0,"file_type":"FOLDER","parent_id":0,"is_folder":true,"is_shared":false},"status":"OK"}"#,
            )
            .create_async()
            .await;
        manager.sync_downloads().await.unwrap();
        pipeline_tick(&manager, &tracker, 24).await.unwrap();
        pipeline_tick(&manager, &tracker, 24).await.unwrap();

        let rows = rows(&db).await;
        assert_eq!(
            rows.len(),
            1,
            "transfer 2 finished outside the retention period"
        );
        let row = &rows[0];
        assert_eq!(row.key, "transfer:1");
        assert_eq!(
            row.outcome,
            putio_sync_db::pipeline::FinishedOutcome::Failed
        );
        assert_eq!(
            row.reason.as_deref(),
            Some("nothing to download (blocked: .exe, .scr)")
        );
        assert_eq!(row.done_at, finished.replace('T', " "));
    }

    #[test]
    fn pipeline_gauges_cover_every_stage_and_state() {
        let mut counts = Counts::default();
        counts.putio.stalled = 2;
        counts.nas.waiting_for_sync = 3;
        let gauges = pipeline_gauges(&counts);
        let expected: usize = putio_sync_telemetry::labels::PIPELINE_STATES
            .iter()
            .map(|(_, states)| states.len())
            .sum();
        assert_eq!(gauges.len(), expected);
        assert!(gauges.contains(&(PipelineStage::Putio, PipelineState::Stalled, 2)));
        assert!(gauges.contains(&(PipelineStage::Nas, PipelineState::WaitingForSync, 3)));
        assert!(gauges.contains(&(PipelineStage::Nas, PipelineState::Queued, 0)));
    }

    #[test]
    fn sync_loop_uses_download_interval() {
        let config = DaemonConfig {
            download_interval: 30,
            watch_interval: 60,
            ..Default::default()
        };
        assert_eq!(loop_intervals(&config), (30, 60));
    }

    fn settings(
        f: impl FnOnce(&mut putio_sync_core::config::Config),
    ) -> putio_sync_core::config::Config {
        let mut config = putio_sync_core::config::Config::default();
        config.watch.enabled = true;
        f(&mut config);
        config
    }

    /// A reconfigure writes what the loops read, wakes them, and moves the stall threshold
    #[tokio::test]
    async fn reconfigure_updates_the_settings_the_loops_read() {
        let daemon = PutioDaemon::new(DaemonConfig::default());
        let handle = daemon.handle();
        let mut sync = daemon.sync_interval.subscribe();
        let woken = daemon.reconfigured.subscribe();

        handle
            .apply(&settings(|c| {
                c.watch.enabled = false;
                c.watch.refresh_cycle = 15;
                c.watch.delete_after_upload = true;
                c.watch.archive_directory = Some(PathBuf::from("/archive"));
                c.sync.interval_secs = 90;
                c.transfers.stall_threshold_hours = 2;
                c.transfers.stall_check_interval_secs = 30;
                c.transfers.finished_retention_hours = 5;
            }))
            .await;

        let config = daemon.get_config().await;
        assert!(!config.watch_enabled);
        assert_eq!(config.watch_interval, 15);
        assert!(config.delete_after_upload);
        assert_eq!(config.archive_dir, Some(PathBuf::from("/archive")));
        assert_eq!(config.download_interval, 90);
        assert_eq!(config.stall_check_interval, 30);
        assert_eq!(config.finished_retention_hours, 5);
        assert_eq!(
            daemon.stall_tracker().threshold(),
            Duration::from_secs(7200)
        );
        assert!(sync.has_changed().unwrap());
        assert_eq!(*sync.borrow_and_update(), 90);
        assert!(woken.has_changed().unwrap());
    }

    /// A flag-pinned interval wins over the config; the others still follow it
    #[tokio::test]
    async fn pinned_intervals_ignore_the_config() {
        let daemon = PutioDaemon::new(DaemonConfig::default());
        let handle = daemon.handle().with_pins(Pins {
            watch_interval: Some(45),
            download_interval: None,
        });
        handle
            .apply(&settings(|c| {
                c.watch.refresh_cycle = 15;
                c.sync.interval_secs = 600;
            }))
            .await;
        let config = daemon.get_config().await;
        assert_eq!(config.watch_interval, 45);
        assert_eq!(config.download_interval, 600);

        let pinned = daemon.handle().with_pins(Pins {
            watch_interval: None,
            download_interval: Some(120),
        });
        pinned
            .apply(&settings(|c| c.sync.interval_secs = 600))
            .await;
        assert_eq!(daemon.get_config().await.download_interval, 120);
        assert_eq!(*daemon.sync_interval.subscribe().borrow(), 120);
    }

    /// The watch loop follows `watch_enabled`, the interval and `delete_after_upload` as
    /// they change, with no restart
    #[tokio::test(start_paused = true)]
    async fn the_watch_loop_follows_the_live_config() {
        use std::sync::Mutex;
        let daemon = PutioDaemon::new(DaemonConfig {
            watch_interval: 60,
            ..Default::default()
        });
        let scans: Arc<Mutex<Vec<bool>>> = Arc::default();
        let seen = scans.clone();
        let task = tokio::spawn(PutioDaemon::run_watch_cycles(
            daemon.config.clone(),
            daemon.reconfigured.subscribe(),
            move |delete| {
                let seen = seen.clone();
                async move { seen.lock().unwrap().push(delete) }
            },
        ));
        let count = || scans.lock().unwrap().len();
        let handle = daemon.handle();
        let advance = |secs| tokio::time::sleep(Duration::from_secs(secs));

        advance(1).await;
        assert_eq!(count(), 1, "first scan at once");
        advance(60).await;
        assert_eq!(count(), 2, "then every 60 s");

        // A shorter interval applies to the wait in progress
        handle
            .apply(&settings(|c| c.watch.refresh_cycle = 10))
            .await;
        advance(10).await;
        assert_eq!(count(), 3);
        advance(10).await;
        assert_eq!(count(), 4);

        // Off: no scans, whatever the interval
        handle
            .apply(&settings(|c| {
                c.watch.refresh_cycle = 10;
                c.watch.enabled = false;
            }))
            .await;
        advance(35).await;
        assert_eq!(count(), 4);

        // On again: the scan starts at once, with the new delete_after_upload
        handle
            .apply(&settings(|c| {
                c.watch.refresh_cycle = 10;
                c.watch.enabled = true;
                c.watch.delete_after_upload = true;
            }))
            .await;
        advance(1).await;
        assert_eq!(count(), 5);
        assert_eq!(scans.lock().unwrap().last(), Some(&true));
        task.abort();
    }

    #[test]
    fn test_daemon_config_default() {
        let config = DaemonConfig::default();
        assert_eq!(config.watch_interval, 60);
        assert!(config.watch_dirs.is_empty());
    }

    /// `watch.archive_directory` reaches the watcher at startup, as a live settings save
    /// already does (no network: the client is only constructed)
    #[tokio::test]
    async fn watcher_starts_with_archive_directory() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("processed");
        let config = DaemonConfig {
            watch_dirs: vec![dir.path().to_path_buf()],
            archive_dir: Some(archive.clone()),
            parent_id: Some(9),
            ..Default::default()
        };
        let mut daemon = PutioDaemon::new(config);
        daemon.initialize().await.unwrap();

        let watcher = daemon.get_file_watcher().expect("a watcher");
        let started = watcher.get_config();
        assert_eq!(started.archive_dir, Some(archive));
        assert_eq!(started.parent_id, Some(9));
        assert_eq!(started.watch_dirs, vec![dir.path().to_path_buf()]);
    }

    /// The watcher exists with no watch folder, so a folder added later is scanned; until
    /// then a scan finds nothing and never calls Put.io
    #[tokio::test]
    async fn watcher_is_built_without_watch_folders() {
        let mut daemon = PutioDaemon::new(DaemonConfig::default());
        daemon.initialize().await.unwrap();
        let watcher = daemon.get_file_watcher().expect("a watcher");
        let client = daemon.get_putio().unwrap();
        let stats = watcher.scan_once(&*client, false, None).await.unwrap();
        assert_eq!(stats.files_found, 0);
        assert_eq!(stats.files_failed, 0);

        let dir = tempfile::tempdir().unwrap();
        watcher.update_config(WatcherConfig::new(vec![dir.path().to_path_buf()], None, 60));
        assert_eq!(
            watcher.get_config().watch_dirs,
            vec![dir.path().to_path_buf()]
        );
    }

    /// Every download setting reaches the local download manager, not only the few the
    /// daemon used to copy (no network: the client is only constructed)
    #[tokio::test]
    async fn download_settings_reach_the_manager() {
        let dir = tempfile::tempdir().unwrap();
        let download = putio_sync_download::DownloadConfig {
            target_directory: dir.path().to_path_buf(),
            on_existing: putio_sync_core::config::ExistingFile::Overwrite,
            resume_enabled: false,
            buffer_size_mb: 48,
            bandwidth_limit_bytes_per_sec: Some(1_048_576),
            bandwidth_schedule: Vec::new(),
            slow_limit_bytes_per_sec: 300_000,
            max_retries: 9,
            retry_initial_delay_secs: 11,
            min_free_space_bytes: 0,
            windows: Vec::new(),
            pause_free_space_bytes: 0,
            resume_free_space_bytes: 0,
            require_folder_marker: true,
            workers: 3,
            delete_after_download: true,
            stream_mp4: true,
            rules: putio_sync_core::rules::RuleSet::from_config(
                &putio_sync_core::config::DownloadConfig {
                    blocked_extensions: vec!["iso".to_string()],
                    ..Default::default()
                },
            ),
            verify: putio_sync_download::manager::VerifySettings::default(),
        };
        let config = DaemonConfig {
            database_path: Some(dir.path().join(".putiosync.db")),
            download: download.clone(),
            ..Default::default()
        };
        let mut daemon = PutioDaemon::new(config);
        daemon.initialize().await.unwrap();

        let manager = daemon.get_download_manager().expect("local mode");
        assert_eq!(manager.get_config().await, download);
    }

    /// A row a crash left in `downloading` is pending again once the daemon has
    /// initialised, before any worker starts
    #[tokio::test]
    async fn initialize_requeues_interrupted_downloads() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join(".putiosync.db");
        {
            let db = Database::new(&db_path).await.unwrap();
            db.queue()
                .add(
                    1,
                    "a.mkv",
                    10,
                    "",
                    "",
                    4,
                    putio_sync_db::models::QueueStatus::Pending,
                )
                .await
                .unwrap();
            db.queue()
                .update_status(1, putio_sync_db::models::QueueStatus::Downloading)
                .await
                .unwrap();
        }
        let config = DaemonConfig {
            database_path: Some(db_path),
            download: putio_sync_download::DownloadConfig {
                target_directory: dir.path().to_path_buf(),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut daemon = PutioDaemon::new(config);
        daemon.initialize().await.unwrap();

        let rows = daemon
            .get_database()
            .unwrap()
            .queue()
            .get_all()
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].status, "pending");
        assert_eq!(rows[0].priority, 4);
        assert_eq!(
            daemon
                .get_download_manager()
                .unwrap()
                .active_workers()
                .await,
            0
        );
    }

    #[test]
    fn test_daemon_creation() {
        let config = DaemonConfig::default();
        let daemon = PutioDaemon::new(config);
        assert!(daemon.client.is_none());
        assert!(daemon.database.is_none());
        assert!(daemon.download_mode.is_none());
    }
}
