//! Daemon command implementation
//!
//! Delegates to the putio-sync-daemon crate for full daemon functionality

use anyhow::{anyhow, Context, Result};
use putio_sync_client::Provider;
use putio_sync_core::cleanup::EmptyFolderCleanup;
use putio_sync_core::config::{AuthMethod, Config, ExistingFile};
use putio_sync_core::events::{self, Payload};
use putio_sync_daemon::{DaemonConfig, Pins, PutioDaemon};
use putio_sync_doctor::Doctor;
use putio_sync_download::DownloadConfig;
use putio_sync_hooks::HooksService;
use putio_sync_notify::EmailService;
use putio_sync_plugins::PluginsService;
use putio_sync_storage::StorageService;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use tracing::{info, warn};

/// Execute the daemon command
///
/// This creates a daemon configuration from CLI arguments and config file,
/// then delegates to PutioDaemon for execution.
#[allow(clippy::too_many_arguments)]
pub async fn execute_daemon(
    download_interval: Option<u64>,
    watch_interval: Option<u64>,
    watch_paths: Vec<PathBuf>,
    filter: Option<String>,
    on_existing: Option<ExistingFile>,
    delete_after: bool,
    delete_empty_folders: Option<bool>,
    parent_id: Option<i64>,
    watch_only: bool,
    download_only: bool,
    archive_dir: Option<PathBuf>,
    delete_torrents: bool,
    config_path: Option<PathBuf>,
) -> Result<()> {
    info!("🚀 Starting Put.io sync daemon");

    // Load configuration
    let config_file_path = config_path
        .or_else(|| Config::default_path().ok())
        .ok_or_else(|| anyhow!("Could not determine config file path"))?;

    // Panic hook and the unclean-stop marker (feature 058); dropped on a clean stop
    let crash_session = putio_sync_core::crash::start(
        Some(&config_file_path),
        putio_sync_update::channel::Channel::detect().kind(),
    );

    // The first start after "Update now" is a trial: it rolls back unless it gets as far as
    // a running API (feature 055 US3). The old version ran with this config, so
    // landing in setup mode counts as a failed start too.
    let config_dir = config_file_path
        .parent()
        .unwrap_or(std::path::Path::new("."))
        .to_path_buf();
    let _trial = start_trial(&config_dir);

    // Without a usable config, wait in setup mode instead of exiting (feature 013)
    while let Some((base, reasons)) = super::setup_mode::needs_setup(&config_file_path).await {
        if !super::setup_mode::run(&config_file_path, base, reasons).await? {
            return Ok(());
        }
    }

    info!("Loading configuration from: {}", config_file_path.display());
    let config = Config::load(&config_file_path)
        .context("Failed to load configuration. Have you run 'putio-sync login'?")?;

    // Invalid settings only warn for now (a release from now they will stop the start);
    // a reload of the file refuses them and keeps the running config
    if let Err(e) = config.validate() {
        warn!(error = %e, "The configuration has a setting that will be refused in a future release; fix it in the config file");
    }
    // An unknown `[provider] name` is refused now: there is nothing to run without a
    // provider (feature 069)
    let provider = config.provider.info()?;
    // With `[providers.<name>]` sections several run side by side (feature 071): a
    // background job starts when any of them has a use for it, and a watch folder adds
    // to the default one
    let in_use = putio_sync_core::provider::in_use(&config)?;
    let capabilities = in_use
        .iter()
        .fold(putio_sync_client::Capabilities::default(), |all, p| {
            all.or(p.capabilities)
        });
    if in_use.len() > 1 {
        let names: Vec<&str> = in_use.iter().map(|p| p.label).collect();
        warn!(
            providers = names.join(", "),
            "Several providers in one install is experimental"
        );
    }
    for (job, _) in jobs_off(&capabilities) {
        info!(
            job,
            provider = provider.name,
            "Not started: not available with this provider"
        );
    }

    let auth = config.auth.clone().ok_or_else(|| {
        anyhow!("No authentication credentials found. Please run 'putio-sync login' first.")
    })?;

    // Another provider than Put.io is made here, from the same `[auth]`, and handed to
    // the daemon; its token is never given to a Put.io client (feature 071)
    // Several providers are made here too, each from its own token.
    let other_provider =
        if provider.name == putio_sync_client::DEFAULT_PROVIDER && in_use.len() == 1 {
            None
        } else {
            Some(putio_sync_core::provider::connect_all_saving(
                &config,
                Some(&config_file_path),
            )?)
        };

    // Extract OAuth token from auth config
    let oauth_token = match auth.auth_method {
        _ if other_provider.is_some() => String::new(),
        AuthMethod::Token => auth.token.ok_or_else(super::missing_token)?,
        AuthMethod::AppPassword => {
            // For app password, we'll need to create a client and get a session token
            // For now, return an error as daemon mode requires OAuth token
            return Err(anyhow!(
                "The daemon needs an OAuth token. Run 'putio-sync login' to get one; app passwords only \
                 work with the list and download commands."
            ));
        }
    };

    // Determine watch directories; none on a provider that takes no .torrent file
    let watch_takes_torrents = config
        .watch
        .provider
        .as_deref()
        .and_then(putio_sync_client::provider_info)
        .map_or(provider.capabilities.torrent_file, |named| {
            named.capabilities.torrent_file
        });
    let watch_dirs = if !watch_takes_torrents {
        Vec::new()
    } else if watch_paths.is_empty() {
        config.watch.paths.clone()
    } else {
        watch_paths
    };

    // These flags were never wired into the daemon: it reads the config file for all of them
    if filter.is_some() {
        warn!("--filter is deprecated and ignored by the daemon; use [[download.rules]] or download.whitelist_patterns / blacklist_patterns in the config file");
    }
    if delete_after {
        warn!("--delete-after is deprecated and ignored by the daemon; set download.delete_after_download = true in the config file");
    }
    if delete_empty_folders.is_some() {
        warn!("--delete-empty-folders is deprecated and ignored by the daemon; set download.delete_empty_folders in the config file");
    }
    if watch_only {
        warn!("--watch-only is deprecated and ignored by the daemon; set watch.enabled and watch.paths in the config file");
    }
    if download_only {
        warn!("--download-only is deprecated and ignored by the daemon; leave watch.paths empty in the config file");
    }
    if archive_dir.is_some() {
        warn!("--archive-dir is deprecated and ignored by the daemon; set watch.archive_directory in the config file");
    }
    if delete_torrents {
        warn!("--delete-torrents is deprecated and ignored by the daemon; set watch.delete_after_upload = true in the config file");
    }

    // Moves a 0.2.x database out of the download folder on the first start
    let database_path = putio_sync_core::database::prepare(&config, Some(&config_file_path)).await;

    // --watch-interval and --download-interval pin their interval over the config file's
    let pins = Pins {
        watch_interval,
        download_interval,
    };

    // Create daemon configuration
    let mut daemon_config = daemon_config(
        &config,
        database_path,
        oauth_token,
        watch_dirs,
        pins,
        parent_id,
    );
    // --on-existing / --skip-existing for this run; folder rules still win per folder
    if let Some(choice) = on_existing {
        daemon_config.download.on_existing = choice;
    }

    let queue_db = Arc::new(OnceLock::new());
    let metrics = crate::telemetry::start(
        &config,
        queue_db.clone(),
        daemon_config.download.workers,
        daemon_config.download.target_directory.clone(),
    )
    .await?;

    // Hand edits of the config file reach the running services (FR-016): the hub holds
    // the running config, the watcher below publishes valid edits, and the subscribers
    // (the API's, once it exists, and the daemon's) apply them
    let hub = Arc::new(putio_sync_core::config_hub::ConfigHub::new(
        super::daemon_runtime_config(config.clone()).context("Failed to read the API settings")?,
    ));
    putio_sync_core::config_hub::spawn_file_watcher(
        config_file_path.clone(),
        std::time::Duration::from_secs(2),
        hub.clone(),
        super::daemon_reload,
    );

    info!("Daemon configuration:");
    let download = &daemon_config.download;
    info!(
        "  Download directory: {}",
        download.target_directory.display()
    );
    info!(
        "  Watch directories: {} paths",
        daemon_config.watch_dirs.len()
    );
    for path in &daemon_config.watch_dirs {
        info!("    - {}", path.display());
    }
    info!(
        "  Watch interval: {}s{}",
        daemon_config.watch_interval,
        if watch_interval.is_some() {
            " (--watch-interval)"
        } else {
            ""
        }
    );
    info!(
        "  Put.io sync interval: {}s{}",
        daemon_config.download_interval,
        if download_interval.is_some() {
            " (--download-interval)"
        } else {
            ""
        }
    );
    info!("  Download workers: {}", download.workers);
    info!("  Buffer size: {}MB", download.buffer_size_mb);
    info!(
        "  Bandwidth limit: {}",
        download
            .bandwidth_limit_bytes_per_sec
            .map_or("unlimited".to_string(), |b| format!("{} bytes/s", b))
    );
    info!(
        "  Retries: {} (initial delay {}s)",
        download.max_retries, download.retry_initial_delay_secs
    );
    info!("  On existing: {}", download.on_existing);
    info!("  Resume partial downloads: {}", download.resume_enabled);
    info!("  Parent folder ID: {:?}", daemon_config.parent_id);
    info!(
        "  Delete after download: {}",
        download.delete_after_download
    );
    info!(
        "  Delete after upload: {}",
        daemon_config.delete_after_upload
    );
    info!("  Archive directory: {:?}", daemon_config.archive_dir);
    info!(
        "  Blocked extensions: {}",
        if config.download.blocked_extensions.is_empty() {
            "none".to_string()
        } else {
            config.download.blocked_extensions.join(", ")
        }
    );
    info!("  Folder rules: {}", config.download.rules.len());
    info!(
        "  Empty-folder cleanup: {} (daily at {}, min age {}h)",
        if config.cleanup.enabled {
            "enabled"
        } else {
            "disabled"
        },
        config.cleanup.run_at,
        config.cleanup.min_age_hours
    );
    info!(
        "  Put.io storage: warn below {}% free, free up to {}%, automatic free-up {}",
        config.storage.warn_free_percent,
        config.storage.target_free_percent,
        if config.storage.auto_free {
            format!("daily at {}", config.storage.run_at)
        } else {
            "off".to_string()
        }
    );

    // Create and start daemon
    let mut daemon =
        PutioDaemon::new(daemon_config).with_watch_provider(config.watch.provider.clone());
    if let Some(other) = other_provider {
        daemon = daemon.with_provider(other.provider);
        // Put.io beside another provider: the jobs only Put.io has still get its client
        if let Some(putio) = other.putio.filter(|_| in_use.len() > 1) {
            daemon = daemon.with_putio(putio);
        }
    }

    info!("Initializing daemon components...");
    daemon
        .initialize()
        .await
        .context("Failed to initialize daemon")?;

    if let Some(db) = daemon.get_database() {
        let _ = queue_db.set(db);
    }

    // One cleanup service for the daily run and the API, so their runs never overlap
    let cleanup = daemon
        .get_client()
        .map(|client| Arc::new(EmptyFolderCleanup::from_config(client, &config)));
    // The daily run is not scheduled where there are no folders; the API's own run
    // answers "not available"
    if let Some(cleanup) = cleanup.as_ref().filter(|_| capabilities.folders) {
        daemon = daemon.with_cleanup(cleanup.clone());
    }

    // One storage service for the daemon's loop and the API, so free-ups never overlap
    let storage = daemon.get_client().map(|client| {
        Arc::new(StorageService::from_config(
            client,
            daemon.get_database(),
            &config,
        ))
    });
    if let Some(storage) = &storage {
        daemon = daemon.with_storage(storage.clone());
    }

    // One hooks service for the event bus and the API, so a test event and a settings
    // save reach the hooks that run (feature 027)
    let hooks = Arc::new(HooksService::new(config.hooks.clone()));
    hooks.start();
    // Email notifications (feature 030), shared the same way
    let email = EmailService::new(config.notifications.smtp.clone());
    email.start();

    // What runs once for each file stream mode keeps on Put.io (feature 022). The MP4
    // step reads `download.stream_mp4` each pass; the organise step (feature 023) reads
    // `[organise]` from the organiser the API also configures.
    let mut organiser = None;
    if let (Some(manager), Some(client)) = (daemon.get_download_manager(), daemon.get_client()) {
        let mut steps: Vec<Arc<dyn putio_sync_download::ArrivedStep>> = Vec::new();
        if let Some(putio) = daemon.get_putio().filter(|_| capabilities.mp4_conversion) {
            steps.push(Arc::new(putio_sync_download::Mp4Step::new(putio)));
        }
        if let Some(db) = daemon.get_database().filter(|_| capabilities.move_rename) {
            let o = Arc::new(putio_sync_download::Organiser::new(
                client,
                db,
                &manager,
                config.organise.clone(),
            ));
            steps.push(Arc::new(putio_sync_download::OrganiseStep::new(o.clone())));
            organiser = Some(o);
        }
        manager.set_arrived_steps(steps);
    }

    // One processing pipeline for the daemon's tick and the API (feature 038). With no
    // `stage` hooks it only records the steps it passes through.
    let pipeline = match daemon.get_database() {
        Some(db) => {
            let pipeline = Arc::new(putio_sync_pipeline::Pipeline::new(db, &config).await);
            pipeline.startup().await;
            pipeline.start();
            Some(pipeline)
        }
        None => None,
    };
    if let Some(pipeline) = &pipeline {
        daemon = daemon.with_pipeline(pipeline.clone());
        if let Some(manager) = daemon.get_download_manager() {
            manager.set_redirect(pipeline.clone());
            manager.set_delete_gate(pipeline.clone());
        }
        if let Some(client) = daemon.get_putio().filter(|_| capabilities.subtitle_lookup) {
            pipeline.use_putio(client);
        }
    }

    // One plugins service likewise (feature 028)
    let plugins = Arc::new(PluginsService::from_config(
        &config,
        Some(config_file_path.as_path()),
    ));
    plugins.start();
    // A stage may name a plugin as a step (feature 057)
    if let Some(pipeline) = &pipeline {
        pipeline.set_step_plugins(plugins.clone());
    }
    // Their filters, rename rules and folder rules join the sync (feature 028)
    if let Some(manager) = daemon.get_download_manager() {
        manager.set_sync_hooks(plugins.clone());
    }

    // One doctor for the scheduled runs and the API, so the Doctor page shows both
    let doctor = match (daemon.get_client(), &cleanup) {
        (Some(client), Some(cleanup)) => Some(Arc::new(
            Doctor::new(
                config.clone(),
                client,
                daemon.get_database(),
                cleanup.clone(),
            )
            .with_stalls(daemon.stall_tracker())
            .with_hooks(hooks.clone())
            .with_plugins(plugins.clone())
            .with_config_path(Some(config_file_path.clone()))
            .with_metrics(),
        )),
        _ => None,
    };
    if let Some(doctor) = &doctor {
        daemon = daemon.with_doctor(doctor.clone());
    }

    // One media server for the daemon (it says goodbye on shutdown) and the API (its
    // Settings page applies changes), feature 022
    let media_server = Arc::new(putio_sync_dlna::MediaServer::new(
        // Without folders there is no cloud folder to show; downloads are still served
        daemon.get_putio().filter(|_| capabilities.folders),
        config_file_path
            .parent()
            .unwrap_or(std::path::Path::new(".")),
    ));
    media_server.update(&config).await;
    daemon = daemon.with_media_server(media_server.clone());

    // One update checker for its schedule and the API (feature 055). Setup mode has none.
    let mut updates = putio_sync_update::UpdateService::new(
        config.updates.clone(),
        daemon.get_database(),
        putio_sync_update::channel::Channel::detect(),
    );
    if let Ok(exe) = std::env::current_exe() {
        updates = updates.with_install(exe, config_dir.clone());
    }
    if let Some(manager) = daemon.get_download_manager() {
        updates = updates.with_busy_source(move || {
            let manager = manager.clone();
            Box::pin(async move {
                manager
                    .get_active_downloads()
                    .await
                    .map_or(0, |active| active.len())
            })
        });
    }
    let stop = daemon.stop_handle();
    let updates = updates.with_restart(move || stop.notify_one());
    updates.start();

    // API and web UI on the daemon's own engine (feature 004). Needs a local download
    // manager, so it is skipped when downloads are delegated to a remote API.
    // The arr service owns the transfers Radarr and Sonarr sent: a stalled one is handed
    // back to it (feature 074). Without the API there is no arr service.
    let mut stalled_owner: Option<Arc<dyn putio_sync_core::stall::StalledOwner>> = None;
    let api = match (daemon.get_client(), daemon.get_download_manager()) {
        (Some(client), Some(download_manager)) => {
            let state = putio_sync_api::AppState::new(
                config.clone(),
                Some(config_file_path),
                client,
                daemon.get_database(),
                download_manager,
                daemon.get_file_watcher(),
            )
            .with_stall_tracker(daemon.stall_tracker())
            .with_hub(hub.clone())
            .with_watch_interval_pinned(pins.watch_interval.is_some())
            .on_daemon();
            let state = match &cleanup {
                Some(cleanup) => state.with_cleanup(cleanup.clone()),
                None => state,
            };
            let state = match &doctor {
                Some(doctor) => state.with_doctor(doctor.clone()),
                None => state,
            };
            let state = match &storage {
                Some(storage) => state.with_storage(storage.clone()),
                None => state,
            };
            let state = match &pipeline {
                Some(pipeline) => state.with_pipeline(pipeline.clone()),
                None => state,
            };
            let state = state
                .with_hooks(hooks.clone())
                .with_email(email.clone())
                .with_plugins(plugins.clone())
                .with_media_server(media_server.clone())
                .with_updates(updates.clone());
            let state = match &organiser {
                Some(organiser) => state.with_organiser(organiser.clone()),
                None => state,
            };
            if let Some(arr) = &state.arr {
                stalled_owner = Some(arr.service.clone());
            }
            putio_sync_api::live::spawn_config_subscriber(state.clone());
            crate::api_listener::start(&config, state).await?
        }
        _ => {
            warn!("API listener not started: no local download manager (api.enabled is set)");
            None
        }
    };
    if let Some(owner) = stalled_owner {
        daemon = daemon.with_stalled_owner(owner);
    }
    // The daemon's loops and both listeners follow every published config, whoever
    // published it
    let handle = daemon.handle().with_pins(pins);
    let signed_in = daemon.get_client();
    // Outages and a refused token become events, once each (feature 057)
    if let Some(client) = &daemon.get_putio() {
        putio_sync_core::health::PutioWatch::default().attach(client);
    }
    let mut published = hub.subscribe();
    let mut applied = Arc::new(config.clone());
    tokio::spawn(async move {
        while published.changed().await.is_ok() {
            let snapshot = published.borrow_and_update().clone();
            // Names only, so no value can leak through the event (feature 057)
            let sections = putio_sync_core::restart::changed_sections(&applied, &snapshot.config);
            applied = snapshot.config.clone();
            if let Some(client) = &signed_in {
                apply_token(&**client, provider.label, &snapshot.config);
                apply_member_tokens(&**client, &snapshot.config);
            }
            handle.apply(&snapshot.config).await;
            if let Some(api) = &api {
                api.apply(&snapshot.config);
            }
            metrics.apply(&snapshot.config).await;
            if !sections.is_empty() {
                events::emit(Payload::ConfigChanged(events::ConfigChanged { sections }));
            }
        }
    });

    // Healthy: keep this version
    putio_sync_update::trial::commit(&config_dir);

    info!("✅ Daemon initialized successfully");
    info!("🔄 Starting daemon loop...");
    info!("Press Ctrl+C to stop");

    // Hooks and plugins are loaded and subscribed: say so (feature 057)
    let started = std::time::Instant::now();
    events::emit(Payload::DaemonStarted(events::DaemonStarted {
        pid: std::process::id(),
    }));
    let ran = daemon.start().await;
    events::emit(Payload::DaemonStopping(events::DaemonStopping {
        uptime_seconds: started.elapsed().as_secs_f64(),
    }));
    // Let hooks and plugins finish the events already on the bus; the daemon's own
    // shutdown used most of Docker's 10 s grace, so this gets 2 s
    let drain = std::time::Duration::from_secs(2);
    let (hooks_done, plugins_done) = tokio::join!(hooks.drain(drain), plugins.drain(drain));
    if !hooks_done || !plugins_done {
        warn!("Stopped with hook or plugin events still running");
    }
    // Each working plugin gets `on_unload`, under its own time limit; the wait here is
    // short so the stop stays inside the grace period
    if !plugins.shutdown(drain).await {
        warn!("Stopped with a plugin still unloading");
    }
    ran.context("Daemon execution failed")?;

    if updates.restart_requested() {
        // The exec below skips destructors: this stop is clean
        drop(crash_session);
        let e = putio_sync_update::swap::restart_self();
        return Err(anyhow!("Could not restart into the new version: {e}"));
    }
    info!("👋 Daemon stopped gracefully");
    Ok(())
}

/// Rolls the update back when the trial start returns an error before [`trial::commit`]
///
/// [`trial::commit`]: putio_sync_update::trial::commit
struct TrialGuard(PathBuf);

impl Drop for TrialGuard {
    fn drop(&mut self) {
        if putio_sync_update::trial::in_trial() {
            putio_sync_update::trial::roll_back_and_restart(
                &self.0,
                "stopped with an error at start",
            );
        }
    }
}

/// Check `update-pending.json` in `config_dir`: roll back, start the trial, or do nothing
fn start_trial(config_dir: &std::path::Path) -> Option<TrialGuard> {
    use putio_sync_update::{trial, version::Version};
    match trial::on_start(config_dir, Version::current()) {
        trial::Start::Normal => return None,
        trial::Start::RollBack(reason) => {
            trial::roll_back_and_restart(config_dir, &reason);
            return None;
        }
        trial::Start::Trial => {}
    }
    info!("First start after an update: rolling back unless the API is up within 90s");
    trial::arm(config_dir, trial::DEADLINE);
    // The quickstart's failed-start check (debug builds only)
    #[cfg(debug_assertions)]
    if std::env::var("PUTIO_SYNC_TEST_FAIL_START").as_deref() == Ok("1") {
        panic!("PUTIO_SYNC_TEST_FAIL_START is set");
    }
    Some(TrialGuard(config_dir.to_path_buf()))
}

/// The background jobs the daemon does not start on a provider with `capabilities`,
/// each with the feature it needs (feature 069). Put.io has them all, so none.
pub(crate) fn jobs_off(
    capabilities: &putio_sync_client::Capabilities,
) -> Vec<(&'static str, putio_sync_client::Feature)> {
    use putio_sync_client::Feature;
    [
        ("watch folders", Feature::TorrentFile),
        ("empty-folder cleanup", Feature::Folders),
        ("media server cloud folder", Feature::Folders),
        ("MP4 conversion", Feature::Mp4Conversion),
        ("organising", Feature::MoveRename),
        ("subtitle lookup", Feature::SubtitleLookup),
    ]
    .into_iter()
    .filter(|(_, feature)| !capabilities.has(*feature))
    .collect()
}

/// Give the daemon's shared provider the config's `[auth] token`, so every service uses
/// a new token from its next request. A config without a token keeps the one in use.
/// `label` is the provider's name as people know it (`Put.io`).
fn apply_token(client: &dyn Provider, label: &str, config: &Config) {
    let token = config
        .auth
        .as_ref()
        .filter(|auth| auth.auth_method == AuthMethod::Token)
        .and_then(|auth| auth.token.clone())
        .filter(|token| !token.trim().is_empty());
    match token {
        Some(token) => {
            if client.set_token(token) {
                info!("{label} token changed; using the new one");
            }
        }
        None => warn!(
            "{label} token not applied: the config has no [auth] token; keeping the one in use"
        ),
    }
}

/// Give each provider beside the default one its `[providers.<name>] token`, so a
/// token renewed or pasted while the daemon runs is used from the next request
fn apply_member_tokens(client: &dyn Provider, config: &Config) {
    for member in client.members().unwrap_or_default().iter().skip(1) {
        let token = config
            .providers
            .get(member.name())
            .and_then(|section| section.token.clone())
            .filter(|token| !token.trim().is_empty());
        if let Some(token) = token {
            if member.set_token(token) {
                info!("{} token changed; using the new one", member.name());
            }
        }
    }
}

/// The daemon's configuration from `config.toml` and the CLI arguments. Every
/// `[download]` setting goes through the shared `DownloadConfig::from` conversion.
fn daemon_config(
    config: &Config,
    database_path: PathBuf,
    oauth_token: String,
    watch_dirs: Vec<PathBuf>,
    pins: Pins,
    parent_id: Option<i64>,
) -> DaemonConfig {
    DaemonConfig {
        oauth_token,
        database_path: Some(database_path),
        download: DownloadConfig::from(&config.download),
        watch_dirs,
        // `watch.refresh_cycle` and `sync.interval_secs` follow the config live, unless
        // a flag pins them
        watch_interval: pins
            .watch_interval
            .unwrap_or_else(|| u64::from(config.watch.refresh_cycle))
            .max(1),
        download_interval: pins
            .download_interval
            .unwrap_or(config.sync.interval_secs)
            .max(1),
        parent_id,
        delete_after_upload: config.watch.delete_after_upload,
        archive_dir: config.watch.archive_directory.clone(),
        watch_enabled: config.watch.enabled,
        api_enabled: config.api.enabled,
        api_url: config.api.url.clone(),
        stall_threshold: std::time::Duration::from_secs(
            config.transfers.stall_threshold_hours.saturating_mul(3600),
        ),
        stall_check_interval: config.transfers.stall_check_interval_secs,
        finished_retention_hours: config.transfers.finished_retention_hours,
        precheck: config
            .resolve_precheck()
            .map_err(|e| tracing::warn!(error = %e, "Release pre-check disabled for watch folders"))
            .ok(),
        give_up: putio_sync_daemon::give_up::GiveUpSettings::from_config(config),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Put.io starts every background job; a provider that can do nothing starts none
    /// of the six that need a feature
    #[test]
    fn background_jobs_follow_the_capabilities() {
        use putio_sync_client::{Capabilities, Feature};
        assert!(jobs_off(&Capabilities::PUTIO).is_empty());
        let none = jobs_off(&Capabilities::default());
        assert_eq!(none.len(), 6);
        let only_search = Capabilities {
            search: true,
            torrent_file: true,
            ..Capabilities::default()
        };
        let off = jobs_off(&only_search);
        assert!(!off.iter().any(|(job, _)| *job == "watch folders"));
        assert!(off.contains(&("organising", Feature::MoveRename)));
    }

    /// A new `[auth] token` reaches the shared client; a config without one keeps it
    #[test]
    fn apply_token_follows_the_config() {
        let client = putio_sync_client::PutioApiClient::new("old".to_string());
        let with = |text: &str| Config::from_toml(text).unwrap();
        apply_token(&client, "Put.io", &with("[auth]\ntoken = \"new\"\n"));
        assert_eq!(client.get_auth_header().unwrap(), "Bearer new");
        apply_token(&client, "Put.io", &Config::default());
        apply_token(&client, "Put.io", &with("[auth]\ntoken = \"\"\n"));
        assert_eq!(client.get_auth_header().unwrap(), "Bearer new");
    }

    /// A provider beside the default takes its own section's token, and only that one
    #[test]
    fn member_tokens_follow_their_sections() {
        use std::sync::Arc;
        let putio: Arc<dyn Provider> =
            Arc::new(putio_sync_client::PutioApiClient::new("p".to_string()));
        let other: Arc<dyn Provider> = Arc::new(
            putio_sync_client::realdebrid::RealDebrid::with_base_url("old".to_string(), "http://x"),
        );
        let set = putio_sync_client::Providers::new(putio, vec![other.clone()]).unwrap();
        let with = |text: &str| Config::from_toml(text).unwrap();
        apply_member_tokens(&set, &with("[providers.putio]\ntoken = \"x\"\n"));
        apply_member_tokens(&set, &Config::default());
        assert!(!other.set_token("old".to_string()), "still the old token");
        apply_member_tokens(&set, &with("[providers.real-debrid]\ntoken = \"new\"\n"));
        assert!(!other.set_token("new".to_string()), "the section's token");
    }

    /// `[transfers]` reaches the daemon's stall check (feature 007)
    #[test]
    fn daemon_config_takes_the_stall_settings() {
        let mut config = Config::default();
        config.transfers.stall_threshold_hours = 12;
        config.transfers.stall_check_interval_secs = 120;
        let daemon = daemon_config(
            &config,
            PathBuf::from("/config/.putiosync.db"),
            "t".to_string(),
            vec![],
            Pins::default(),
            None,
        );
        assert_eq!(
            daemon.stall_threshold,
            std::time::Duration::from_secs(12 * 3600)
        );
        assert_eq!(daemon.stall_check_interval, 120);
    }

    /// The intervals come from `watch.refresh_cycle` and `sync.interval_secs`; a flag
    /// pins its own and leaves the other to the config
    #[test]
    fn daemon_config_intervals_follow_the_config_unless_pinned() {
        let mut config = Config::default();
        config.watch.refresh_cycle = 20;
        config.sync.interval_secs = 90;
        let build = |pins| {
            daemon_config(
                &config,
                PathBuf::from("/config/.putiosync.db"),
                "t".to_string(),
                vec![],
                pins,
                None,
            )
        };
        let from_config = build(Pins::default());
        assert_eq!(from_config.watch_interval, 20);
        assert_eq!(from_config.download_interval, 90);

        let pinned = build(Pins {
            watch_interval: Some(45),
            download_interval: None,
        });
        assert_eq!(pinned.watch_interval, 45);
        assert_eq!(pinned.download_interval, 90);
        let pinned = build(Pins {
            watch_interval: None,
            download_interval: Some(120),
        });
        assert_eq!(pinned.watch_interval, 20);
        assert_eq!(pinned.download_interval, 120);

        // A refresh cycle of 0 (which validation refuses) never makes a busy loop
        let mut zero = Config::default();
        zero.watch.refresh_cycle = 0;
        let daemon = daemon_config(
            &zero,
            PathBuf::from("/config/.putiosync.db"),
            "t".to_string(),
            vec![],
            Pins::default(),
            None,
        );
        assert_eq!(daemon.watch_interval, 1);
    }

    /// A reload refuses what startup validation refuses, so a bad hand edit never
    /// replaces the running config
    #[test]
    fn a_reload_refuses_an_invalid_config() {
        assert!(super::super::daemon_reload(Config::default()).is_ok());
        assert!(super::super::server_reload(Config::default()).is_ok());
        let mut config = Config::default();
        config.sync.interval_secs = 1;
        assert!(super::super::daemon_reload(config.clone()).is_err());
        assert!(super::super::server_reload(config).is_err());
    }

    /// `[precheck]` reaches the watch folders' release check (042 US4)
    #[test]
    fn daemon_config_takes_the_precheck() {
        let mut config = Config::default();
        config.precheck.dry_run = true;
        let daemon = daemon_config(
            &config,
            PathBuf::from("/config/.putiosync.db"),
            "t".to_string(),
            vec![],
            Pins::default(),
            None,
        );
        assert!(daemon.precheck.is_some_and(|p| p.dry_run));
    }

    /// Every `[download]` setting the manager has reaches the daemon, not only the
    /// target directory, workers, buffer, delete-after and blocklist it used to copy
    #[test]
    fn daemon_config_takes_every_download_setting() {
        let mut config = Config::default();
        config.download.target_directory = PathBuf::from("/srv/putio");
        config.download.workers = 5;
        config.download.buffer_size_mb = 48;
        config.download.on_existing = Some(ExistingFile::KeepBoth);
        config.download.resume_enabled = false;
        config.download.delete_after_download = true;
        config.download.bandwidth_limit_bytes_per_sec = Some(2_097_152);
        config.download.max_retries = 8;
        config.download.retry_initial_delay_secs = 6;
        config.download.blocked_extensions = vec!["iso".to_string()];

        let daemon = daemon_config(
            &config,
            PathBuf::from("/config/.putiosync.db"),
            "t".to_string(),
            vec![],
            Pins::default(),
            None,
        );
        assert_eq!(
            daemon.download,
            DownloadConfig {
                target_directory: PathBuf::from("/srv/putio"),
                on_existing: ExistingFile::KeepBoth,
                resume_enabled: false,
                buffer_size_mb: 48,
                bandwidth_limit_bytes_per_sec: Some(2_097_152),
                bandwidth_schedule: Vec::new(),
                slow_limit_bytes_per_sec: putio_sync_core::bandwidth::DEFAULT_SLOW_LIMIT,
                max_retries: 8,
                retry_initial_delay_secs: 6,
                workers: 5,
                delete_after_download: true,
                stream_mp4: true,
                rules: putio_sync_core::rules::RuleSet::from_config(&config.download),
                verify: putio_sync_download::manager::VerifySettings::default(),
                min_free_space_bytes: config.download.min_free_space_bytes(),
                windows: config.download.windows.clone(),
                pause_free_space_bytes: config.download.pause_free_space_bytes(),
                resume_free_space_bytes: config.download.resume_free_space_bytes(),
                require_folder_marker: true,
            }
        );
        assert_eq!(
            daemon.database_path,
            Some(PathBuf::from("/config/.putiosync.db"))
        );
    }
}
