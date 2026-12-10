//! # putio-sync-api
//!
//! REST API for putio-sync, providing HTTP endpoints for managing Put.io files,
//! transfers, and local downloads.
//!
//! ## Features
//!
//! - **Files API**: List, get, and delete files from Put.io
//! - **Local Files API**: Manage files in the local sync directory
//! - **Transfers API**: Manage torrent transfers
//! - **Queue API**: Manage download queue
//!
//! ## Usage
//!
//! ```no_run
//! use putio_sync_api::create_app;
//! use putio_sync_core::config::Config;
//!
//! #[tokio::main]
//! async fn main() {
//!     let mut config = Config::default();
//!     config.api.auth_token = Some("change-me".to_string());
//!     let app = create_app(config, None, None, None).await.unwrap();
//!     let listener = tokio::net::TcpListener::bind("0.0.0.0:15432")
//!         .await
//!         .unwrap();
//!     axum::serve(listener, app).await.unwrap();
//! }
//! ```

pub mod changelog;
pub mod error;
pub mod handlers;
pub mod listen;
pub mod live;
pub mod middleware;
pub mod models;
pub mod routes;
pub mod setup;
pub mod signin;
pub mod ui;

use axum::Router;
use putio_sync_client::Provider;
use putio_sync_core::cleanup::EmptyFolderCleanup;
use putio_sync_core::config::Config;
use putio_sync_core::stall::StallTracker;
use putio_sync_db::Database;
use putio_sync_doctor::Doctor;
use putio_sync_download::{DownloadConfig, DownloadManager};
use putio_sync_file_manager::TorrentWatcher;
use putio_sync_hooks::HooksService;
use putio_sync_notify::EmailService;
use putio_sync_plugins::PluginsService;
use putio_sync_storage::StorageService;
use putio_sync_tailscale::TailscaleService;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::RwLock;
use tower_http::compression::CompressionLayer;
use tower_http::trace::TraceLayer;

pub use setup::{setup_router, SetupState};

/// Extract DownloadConfig from Config (the shared `From<&[download]>` conversion)
pub fn extract_download_config(config: &Config) -> DownloadConfig {
    DownloadConfig::from(&config.download)
}

/// Global application state
///
/// This state is shared across all route handlers and provides access to
/// all core services: database, download manager, API client, and configuration.
///
/// Note: a settings save is published to [`AppState::hub`]; the config subscriber
/// ([`live::spawn_config_subscriber`]) applies `[logging]` level and filters from it.
/// What still needs a restart is listed in [`putio_sync_core::restart::RESTART_ONLY`].
#[derive(Clone)]
pub struct AppState {
    /// Application configuration (wrapped in RwLock for settings updates)
    pub config: Arc<RwLock<Config>>,
    /// Path to config file for hot reload and persistence
    pub config_path: Option<Arc<std::path::PathBuf>>,
    /// Put.io API client
    pub client: Arc<dyn Provider>,
    /// Database connection (optional)
    pub database: Option<Arc<Database>>,
    /// Download manager (uses internal RwLock for hot reload)
    pub download_manager: Arc<DownloadManager>,
    /// File watcher (optional, for hot reload)
    pub file_watcher: Option<Arc<TorrentWatcher>>,
    /// When the state was built, for uptime
    pub started_at: Instant,
    /// Failed-authentication limiter shared by the middleware and `/auth/login`
    pub limiter: Arc<middleware::ratelimit::AuthLimiter>,
    /// Failed-authentication limiter of the Transmission RPC alone, so a mis-set Radarr or
    /// Sonarr password can't lock the UI out of the same host
    pub rpc_limiter: Arc<middleware::ratelimit::AuthLimiter>,
    /// Password and OAuth sign-in: the session key, Basic cache and OAuth sign-ins in
    /// progress (feature 019)
    pub sign_in: Arc<signin::SignIn>,
    /// The engine the API runs on, which decides what a settings save reaches live
    pub engine: Engine,
    /// Whether a config reload poller applies `[logging]` level changes from the file.
    /// Both commands start one exactly when the config file exists at startup.
    pub logging_reload: bool,
    /// Whether `--watch-interval` pins the daemon's scan interval over
    /// `watch.refresh_cycle`
    pub watch_interval_pinned: bool,
    /// Empty-folder cleanup; under `daemon`, the same service runs the daily cleanup
    pub cleanup: Arc<EmptyFolderCleanup>,
    /// Put.io storage (feature 033); under `daemon`, the same service refreshes the
    /// gauges and runs the opt-in daily free-up
    pub storage: Arc<StorageService>,
    /// Stalled-transfer verdicts (feature 007). Empty unless the daemon's tracker is
    /// swapped in with [`AppState::with_stall_tracker`].
    pub stall_tracker: Arc<StallTracker>,
    /// The Put.io doctor (feature 010); under `daemon`, the one its schedule runs
    pub doctor: Arc<Doctor>,
    /// Radarr/Sonarr download client (feature 011); `None` without a database. It's built
    /// even when `[arr]` is off, so turning it on from Settings needs no restart
    /// (feature 018); the RPC checks `enabled` per request.
    pub arr: Option<routes::arr::ArrRpc>,
    /// Tailscale on this machine (feature 036); the doctor shares it
    pub tailscale: Arc<TailscaleService>,
    /// Event hooks (feature 027); unstarted unless the caller's started service is
    /// swapped in with [`AppState::with_hooks`]
    pub hooks: Arc<HooksService>,
    /// Email notifications (feature 030); unstarted unless the caller's started service
    /// is swapped in with [`AppState::with_email`]
    pub email: EmailService,
    /// Lua plugins (feature 028); unstarted unless the caller's started service is
    /// swapped in with [`AppState::with_plugins`]
    pub plugins: Arc<PluginsService>,
    /// The addresses the API listens on now (feature 037); empty until a listener set
    /// is attached with [`AppState::with_listening`]
    pub listening: listen::Bound,
    /// The API list `server --bind/--port` gave instead of the configured one
    pub listen_flags: Option<Vec<putio_sync_core::listen::ListenAddr>>,
    /// The processing pipeline (feature 038); `None` until the caller's service is attached
    /// with [`AppState::with_pipeline`]
    pub pipeline: Option<Arc<putio_sync_pipeline::Pipeline>>,
    /// Where the OpenSubtitles Test button connects; `None` is the real service. Tests point
    /// it at a mock server.
    pub opensubtitles_url: Option<String>,
    /// The DLNA media server (feature 022); `None` unless the daemon's is attached with
    /// [`AppState::with_media_server`]
    pub media_server: Option<Arc<putio_sync_dlna::MediaServer>>,
    /// The update checker (feature 055); `None` unless the daemon's is attached with
    /// [`AppState::with_updates`]
    pub updates: Option<putio_sync_update::UpdateService>,
    /// The Put.io organiser (feature 023); `None` unless the daemon's is attached with
    /// [`AppState::with_organiser`]
    pub organiser: Option<Arc<putio_sync_download::Organiser>>,
    /// The running config, published to by every writer and followed by the services
    /// (feature: hot reload). Built from the initial config; share one with the config
    /// file watcher using [`AppState::with_hub`].
    pub hub: Arc<putio_sync_core::config_hub::ConfigHub>,
    /// Where a provider's pasted token is checked, by provider name, instead of the
    /// real service (tests)
    pub provider_bases: Arc<std::collections::BTreeMap<String, String>>,
    /// Rate limit and daily prune of the web UI's usage and error reports (feature 072)
    pub ui_events: Arc<routes::system::ui_events::Gate>,
}

/// The engine behind the API (FR-018: a save says what applies now)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    /// `daemon`: the API shares the daemon's download manager and watcher
    Daemon,
    /// `server`: the API has its own download manager; the `--watch`/`--download`
    /// threads keep their startup config
    Server,
}

impl AppState {
    /// Build the state from an engine the caller already runs (the daemon) or has just
    /// built (`create_app`).
    ///
    /// `config.api.auth_token` must already hold the resolved token (env override
    /// applied); the auth middleware reads it from here.
    pub fn new(
        config: Config,
        config_path: Option<PathBuf>,
        client: Arc<dyn Provider>,
        database: Option<Arc<Database>>,
        download_manager: Arc<DownloadManager>,
        file_watcher: Option<Arc<TorrentWatcher>>,
    ) -> AppState {
        let logging_reload = config_path.as_ref().is_some_and(|path| path.exists());
        putio_sync_core::log_redact::set_secrets(config.secret_values());
        let cleanup = Arc::new(EmptyFolderCleanup::from_config(client.clone(), &config));
        let storage = Arc::new(StorageService::from_config(
            client.clone(),
            database.clone(),
            &config,
        ));
        let tailscale = Arc::new(TailscaleService::new(
            config.tailscale.socket_path(),
            putio_sync_tailscale::Cli::Auto,
        ));
        let hooks = Arc::new(HooksService::new(config.hooks.clone()));
        let plugins = Arc::new(PluginsService::from_config(&config, config_path.as_deref()));
        let doctor = Arc::new(
            Doctor::new(
                config.clone(),
                client.clone(),
                database.clone(),
                cleanup.clone(),
            )
            .with_config_path(config_path.clone())
            .with_tailscale(tailscale.clone())
            .with_hooks(hooks.clone())
            .with_plugins(plugins.clone())
            .with_metrics(),
        );
        let arr = build_arr(&config, &client, database.as_ref(), &download_manager);
        AppState {
            ui_events: Arc::default(),
            hub: Arc::new(putio_sync_core::config_hub::ConfigHub::new(config.clone())),
            provider_bases: Arc::default(),
            arr,
            tailscale,
            hooks,
            email: EmailService::new(config.notifications.smtp.clone()),
            plugins,
            listening: listen::Bound::default(),
            listen_flags: None,
            pipeline: None,
            opensubtitles_url: None,
            sign_in: Arc::new(signin::SignIn::new(
                config_path
                    .as_ref()
                    .and_then(|path| path.parent())
                    .map(|dir| dir.to_path_buf()),
            )),
            media_server: None,
            updates: None,
            organiser: None,
            cleanup,
            storage,
            doctor,
            engine: Engine::Server,
            logging_reload,
            watch_interval_pinned: false,
            config: Arc::new(RwLock::new(config)),
            config_path: config_path.map(Arc::new),
            client,
            database,
            download_manager,
            file_watcher,
            started_at: Instant::now(),
            stall_tracker: Arc::new(StallTracker::default()),
            limiter: Arc::new(middleware::ratelimit::AuthLimiter::new(
                middleware::ratelimit::AUTH_FAILURE_LIMIT,
                middleware::ratelimit::AUTH_FAILURE_WINDOW,
            )),
            rpc_limiter: Arc::new(middleware::ratelimit::AuthLimiter::new(
                middleware::ratelimit::AUTH_FAILURE_LIMIT,
                middleware::ratelimit::AUTH_FAILURE_WINDOW,
            )),
        }
    }

    /// Use `hub`, the one the config file watcher publishes to, instead of the state's own
    pub fn with_hub(mut self, hub: Arc<putio_sync_core::config_hub::ConfigHub>) -> AppState {
        self.hub = hub;
        self
    }

    /// Read stall verdicts from `tracker`, the one the daemon's stall check task feeds
    pub fn with_stall_tracker(mut self, tracker: Arc<StallTracker>) -> AppState {
        self.stall_tracker = tracker;
        self
    }

    /// Ask this Tailscale service instead (tests use a fake daemon)
    pub fn with_tailscale(mut self, tailscale: Arc<TailscaleService>) -> AppState {
        self.tailscale = tailscale;
        self
    }

    /// Apply media server settings to this server, the one the daemon runs
    pub fn with_media_server(
        mut self,
        media_server: Arc<putio_sync_dlna::MediaServer>,
    ) -> AppState {
        self.media_server = Some(media_server);
        self
    }

    /// Report the daemon's update checker on `/update` (feature 055)
    pub fn with_updates(mut self, updates: putio_sync_update::UpdateService) -> AppState {
        self.updates = Some(updates);
        self
    }

    /// Plan and make moves on Put.io with this organiser, the one the daemon runs
    pub fn with_organiser(mut self, organiser: Arc<putio_sync_download::Organiser>) -> AppState {
        self.organiser = Some(organiser);
        self
    }

    /// Report this listener set's addresses (the supervisor serving this state fills it)
    pub fn with_listening(mut self, bound: listen::Bound) -> AppState {
        self.listening = bound;
        self
    }

    /// Record the API list `server` flags gave (reported by `GET /listen`)
    pub fn with_listen_flags(
        mut self,
        entries: Option<Vec<putio_sync_core::listen::ListenAddr>>,
    ) -> AppState {
        self.listen_flags = entries;
        self
    }

    /// The API port to tell others (Tailscale card, Radarr/Sonarr): the first address
    /// listened on, else the first configured one, else 15432
    pub async fn api_port(&self) -> u16 {
        if let Some(addr) = self.listening.first() {
            return addr.port();
        }
        self.config.read().await.api_port()
    }

    /// Mark the state as running on the daemon's own engine (`api_listener::start`)
    pub fn on_daemon(mut self) -> AppState {
        self.engine = Engine::Daemon;
        self
    }

    /// Record that `--watch-interval` pins the daemon's scan interval
    pub fn with_watch_interval_pinned(mut self, pinned: bool) -> AppState {
        self.watch_interval_pinned = pinned;
        self
    }

    /// Share `cleanup` with the daemon's daily run, so a manual run and the daily one
    /// never overlap
    pub fn with_cleanup(mut self, cleanup: Arc<EmptyFolderCleanup>) -> AppState {
        self.cleanup = cleanup;
        self
    }

    /// Check a pasted token of the provider `name` against `url` instead of the real
    /// service
    pub fn with_provider_base_url(mut self, name: &str, url: &str) -> AppState {
        Arc::make_mut(&mut self.provider_bases).insert(name.to_string(), url.to_string());
        self
    }

    /// Share `storage` with the daemon's storage loop, so a manual free-up and the
    /// daily one never overlap
    pub fn with_storage(mut self, storage: Arc<StorageService>) -> AppState {
        self.storage = storage;
        self
    }

    /// Share `doctor` with the daemon's schedule, so the page shows its latest run
    pub fn with_doctor(mut self, doctor: Arc<Doctor>) -> AppState {
        self.doctor = doctor;
        self
    }

    /// Use the caller's started hooks service, so a test event and a settings save
    /// reach the hooks that run
    pub fn with_hooks(mut self, hooks: Arc<HooksService>) -> AppState {
        self.hooks = hooks;
        self
    }

    /// Use the caller's started email service, so a settings save reaches the one that
    /// sends
    pub fn with_email(mut self, email: EmailService) -> AppState {
        self.email = email;
        self
    }

    /// Use the caller's processing pipeline (feature 038), so the Active page shows its
    /// steps and the operator can retry or skip them
    pub fn with_pipeline(mut self, pipeline: Arc<putio_sync_pipeline::Pipeline>) -> AppState {
        // Radarr and Sonarr wait for the steps that change files (R4)
        if let Some(arr) = &self.arr {
            arr.service.set_gate(pipeline.gate());
            // Subtitle matching reads the ids from the *arr history (feature 050)
            pipeline.set_media_lookup(Arc::new(putio_sync_arr::ArrMedia::new(arr.service.clone())));
        }
        self.pipeline = Some(pipeline);
        self
    }

    /// Test the OpenSubtitles settings against `url` instead of the real service
    pub fn with_opensubtitles_url(mut self, url: &str) -> AppState {
        self.opensubtitles_url = Some(url.to_string());
        self
    }

    /// Send OAuth sign-ins to `{base}/{provider}/authorize|token|user|emails` instead of
    /// the real providers
    pub fn with_oauth_base(self, base: &str) -> AppState {
        *self
            .sign_in
            .endpoints
            .write()
            .unwrap_or_else(|e| e.into_inner()) = Some(base.to_string());
        self
    }

    /// Use the caller's started plugins service, so a test, a reload and a settings save
    /// reach the plugins that run
    pub fn with_plugins(mut self, plugins: Arc<PluginsService>) -> AppState {
        self.plugins = plugins;
        self
    }
}

/// The download client; it needs the database to track items. Off settings when `[arr]`
/// is invalid, so the rest of the API still starts.
fn build_arr(
    config: &Config,
    client: &Arc<dyn Provider>,
    database: Option<&Arc<Database>>,
    download_manager: &Arc<DownloadManager>,
) -> Option<routes::arr::ArrRpc> {
    let Some(database) = database else {
        if config.arr.enabled {
            tracing::warn!("Radarr/Sonarr download client disabled: it needs the database");
        }
        return None;
    };
    let settings = config.resolve_arr().unwrap_or_else(|e| {
        tracing::warn!(error = %e, "Radarr/Sonarr download client disabled");
        putio_sync_core::config::ArrSettings {
            enabled: false,
            username: config.arr.username.clone(),
            password: None,
            servers: Vec::new(),
        }
    });
    let service = putio_sync_arr::ArrService::new(
        client.clone(),
        database.clone(),
        download_manager.clone(),
        settings,
        config.download.target_directory.clone(),
    )
    .with_category_providers(
        config
            .arr
            .categories
            .iter()
            .filter_map(|(category, c)| Some((category.clone(), c.provider.clone()?)))
            .collect(),
    );
    let service = match config.resolve_precheck() {
        Ok(precheck) => service.with_precheck(
            precheck,
            putio_sync_core::rules::RuleSet::from_config(&config.download),
        ),
        Err(e) => {
            tracing::warn!(error = %e, "Release pre-check disabled");
            service
        }
    };
    let service = Arc::new(service);
    spawn_hold_ticker(&service);
    Some(routes::arr::ArrRpc::new(service))
}

/// How often held magnets are looked at (043); each has its own next ask time, so a
/// minute is fine and keeps an idle server quiet
const HOLD_TICK: std::time::Duration = std::time::Duration::from_secs(60);

/// Ask the caches again about held magnets that are due. Outside a runtime (some unit
/// tests build the state without one) nothing runs.
fn spawn_hold_ticker(service: &Arc<putio_sync_arr::ArrService>) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let service = Arc::downgrade(service);
    runtime.spawn(async move {
        let mut tick = tokio::time::interval(HOLD_TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let Some(service) = service.upgrade() else {
                return;
            };
            service.release_held(putio_sync_arr::unix_now()).await;
        }
    });
}

/// Build the router for `state`: protected routes behind the auth middleware, plus the
/// public routes, which never require a token.
///
/// The public routes are the base the protected ones merge into, so the merged router
/// keeps the protected fallback: an unknown path needs a token too (401, not 404).
pub fn router(state: AppState) -> Router {
    let protected = Router::new()
        .nest("/putio/files", create_putio_files_router())
        .nest("/putio/transfers", create_putio_transfers_router())
        .nest("/putio/cleanup", routes::putio::cleanup::router())
        .nest("/putio/storage", routes::putio::storage::router())
        .nest("/local/files", create_local_files_router())
        .nest("/local/queue", create_local_queue_router())
        .route(
            "/local/sync",
            axum::routing::post(routes::local::sync::sync_now),
        )
        .nest("/local/downloads", create_local_downloads_router())
        .nest("/local/watcher", create_local_watcher_router())
        .nest("/local/workers", create_local_workers_router())
        .nest("/settings", create_settings_router())
        .nest("/rules", routes::system::rules::router())
        .nest("/stats", create_stats_router())
        .nest("/history", create_history_router())
        .nest("/doctor", routes::system::doctor::router())
        .nest("/library", routes::system::library::router())
        .nest("/hooks", routes::system::hooks::router())
        .nest("/events", routes::system::hooks::events_router())
        .nest("/plugins", routes::system::plugins::router())
        .nest("/bandwidth", routes::system::bandwidth::router())
        .nest("/verify", routes::system::verify::router())
        .nest("/providers", routes::system::providers::router())
        .nest("/arr", routes::arr::router())
        .route("/active", axum::routing::get(routes::active::get_active))
        .route("/active/pause", axum::routing::post(routes::active::pause))
        .route(
            "/active/resume",
            axum::routing::post(routes::active::resume),
        )
        .route(
            "/active/:key/timeline",
            axum::routing::get(routes::active::timeline),
        )
        .route(
            "/active/:key/steps/:id/retry",
            axum::routing::post(routes::active::retry_step),
        )
        .route(
            "/active/:key/steps/:id/skip",
            axum::routing::post(routes::active::skip_step),
        )
        .nest("/releases", routes::releases::router())
        .nest("/search", routes::search::router())
        .nest("/whats-new", routes::system::whats_new::router())
        .nest("/update", routes::system::update::router())
        .nest("/crash-reports", routes::system::crash::router())
        .nest("/usage-stats", routes::system::usage_stats::router())
        .nest("/ui-events", routes::system::ui_events::router())
        .nest("/tailscale", routes::system::tailscale::router())
        .nest("/logs", routes::system::logs::router())
        .nest("/media-server", routes::system::media_server::router())
        .nest("/organise", routes::system::organise::router())
        .nest(
            "/download-folder",
            routes::system::download_folder::router(),
        )
        .route(
            "/listen",
            axum::routing::get(routes::system::network::get_listen),
        )
        .route(
            "/status",
            axum::routing::get(routes::system::status::get_status),
        )
        // Apply authentication middleware to all routes above and to the fallback
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            middleware::auth::require_auth,
        ))
        .with_state(state.clone());

    public_routes(state.clone())
        .merge(protected)
        // The Host check sits outside the routes and inside the header layer, so its 421
        // carries the security headers too
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            middleware::host::require_allowed_host,
        ))
        .layer(axum::middleware::map_response_with_state(
            state.clone(),
            security_headers,
        ))
        .layer(
            TraceLayer::new_for_http().make_span_with(|req: &axum::http::Request<_>| {
                // The callback token is a credential: it never reaches a log line
                let path = putio_sync_core::log_redact::redact(req.uri().path());
                tracing::info_span!("request", method = %req.method(), uri = %path)
            }),
        )
}

/// The Content-Security-Policy of the web UI and the API. The UI loads only its own
/// scripts and stylesheet (no inline script or style, no eval), inline SVG icons as
/// `data:` URLs, and talks only to this server.
pub const CONTENT_SECURITY_POLICY: &str = "default-src 'none'; script-src 'self'; \
     style-src 'self'; img-src 'self' data: blob:; font-src 'self'; connect-src 'self'; \
     base-uri 'none'; form-action 'self'; object-src 'none'; frame-ancestors 'none'";

/// `Permissions-Policy` of every response: nothing here needs a sensor
pub const PERMISSIONS_POLICY: &str = "camera=(), microphone=(), geolocation=()";

/// `Strict-Transport-Security` sent when `public_url` is https
pub const HSTS: &str = "max-age=31536000";

/// Add the hardening headers to `headers`, unless a handler set its own. API responses
/// get `Cache-Control: no-store`; the UI assets set their own caching.
pub(crate) fn add_security_headers(headers: &mut axum::http::HeaderMap, hsts: bool) {
    use axum::http::{header::HeaderName, HeaderValue};
    for (name, value) in [
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("x-frame-options", "DENY"),
        ("content-security-policy", CONTENT_SECURITY_POLICY),
        ("cross-origin-opener-policy", "same-origin"),
        ("permissions-policy", PERMISSIONS_POLICY),
        ("cache-control", "no-store"),
    ] {
        headers
            .entry(HeaderName::from_static(name))
            .or_insert(HeaderValue::from_static(value));
    }
    if hsts {
        headers
            .entry(HeaderName::from_static("strict-transport-security"))
            .or_insert(HeaderValue::from_static(HSTS));
    }
}

/// Add the browser hardening headers to every response. HSTS only when `public_url` is
/// https: on plain HTTP it would do nothing, and a browser that saw it from a name like
/// `nas.local` would refuse HTTP there afterwards.
async fn security_headers(
    axum::extract::State(state): axum::extract::State<AppState>,
    mut response: axum::response::Response,
) -> axum::response::Response {
    let hsts = state
        .config
        .read()
        .await
        .sign_in
        .base_url()
        .is_some_and(|u| u.to_ascii_lowercase().starts_with("https://"));
    add_security_headers(response.headers_mut(), hsts);
    response
}

/// Routes that answer without a token: health, sign-in, and the web UI page and its
/// assets
fn public_routes(state: AppState) -> Router {
    Router::new()
        .route("/health", axum::routing::get(health))
        .route(
            "/auth/status",
            axum::routing::get(routes::system::auth::auth_status),
        )
        .route(
            "/auth/login",
            axum::routing::post(routes::system::auth::login),
        )
        // Password and OAuth sign-in (feature 019)
        .route(
            "/auth/password",
            axum::routing::post(routes::system::auth::password),
        )
        .route(
            "/auth/logout",
            axum::routing::post(routes::system::auth::logout),
        )
        .route(
            "/auth/oauth/:provider",
            axum::routing::get(routes::system::auth::oauth_start),
        )
        .route(
            "/auth/oauth/:provider/callback",
            axum::routing::get(routes::system::auth::oauth_callback),
        )
        // A translation service returns its result here; the token in the path is the
        // credential (feature 026)
        .route(
            "/translate/callback/:token",
            axum::routing::post(routes::translate_callback::callback),
        )
        .route(
            "/",
            axum::routing::get(ui::index).layer(CompressionLayer::new().gzip(true)),
        )
        .route(
            "/assets/*path",
            axum::routing::get(ui::asset).layer(CompressionLayer::new().gzip(true)),
        )
        // Radarr/Sonarr's Transmission client; Basic auth of its own (feature 011)
        .route(
            "/transmission/rpc",
            axum::routing::any(routes::arr::transmission_rpc),
        )
        // The same client as qBittorrent's Web API; a sign-in of its own (feature 067)
        .route("/api/v2/*path", axum::routing::any(routes::qbit::api))
        .with_state(state)
}

/// Create the main application router
///
/// This function creates and configures the main Axum router with all
/// API routes and middleware.
///
/// # Arguments
///
/// * `config` - Application configuration
/// * `database_path` - Optional path to SQLite database file
/// * `config_path` - Optional path to config file for hot reload and persistence
///
/// # Examples
///
/// ```no_run
/// use putio_sync_api::create_app;
/// use putio_sync_core::config::Config;
/// use std::path::PathBuf;
///
/// #[tokio::main]
/// async fn main() {
///     let config = Config::default();
///     let db_path = Some(PathBuf::from("putio-sync.db"));
///     let config_path = Some(PathBuf::from("config.toml"));
///     let app = create_app(config, db_path, config_path, None).await.unwrap();
///     let listener = tokio::net::TcpListener::bind("0.0.0.0:15432")
///         .await
///         .unwrap();
///     axum::serve(listener, app).await.unwrap();
/// }
/// ```
pub async fn create_app(
    config: Config,
    database_path: Option<std::path::PathBuf>,
    config_path: Option<std::path::PathBuf>,
    file_watcher: Option<Arc<TorrentWatcher>>,
) -> Result<Router, Box<dyn std::error::Error>> {
    let state = create_app_state(config, database_path, config_path, file_watcher).await?;
    spawn_arr_refresh(&state).await;
    Ok(router(state))
}

/// The state [`create_app`] builds its router from, for a caller that serves it itself
/// (`server`, feature 037): it attaches what it listens on before building the router
/// and starts the Radarr/Sonarr refresh once it has a port.
pub async fn create_app_state(
    config: Config,
    database_path: Option<std::path::PathBuf>,
    config_path: Option<std::path::PathBuf>,
    file_watcher: Option<Arc<TorrentWatcher>>,
) -> Result<AppState, Box<dyn std::error::Error>> {
    use tracing::{info, warn};

    // The one place the provider is made: `[provider] name`, signed in from `[auth]`.
    // An unknown name is refused here, whatever `Config::validate` was allowed to pass.
    // A renewed device sign-in is saved to the config file
    let client =
        putio_sync_core::provider::connect_all_saving(&config, config_path.as_deref())?.provider;

    // Initialize database (if path provided)
    let database = if let Some(ref db_path) = database_path {
        match Database::new(db_path).await {
            Ok(db) => {
                info!("Database initialized: {}", db_path.display());
                // Real-Debrid keeps which torrents are putio-sync's here (071)
                client.set_ledger(db.ledger());
                Some(Arc::new(db))
            }
            Err(e) => {
                warn!(
                    "Failed to initialize database at {}: {}",
                    db_path.display(),
                    e
                );
                warn!("Continuing without database (download tracking disabled)");
                None
            }
        }
    } else {
        info!("No database path provided, running without persistence");
        None
    };

    // Initialize download manager
    let download_config = extract_download_config(&config);

    let download_manager = if let Some(ref db) = database {
        DownloadManager::new(client.clone(), db.clone(), download_config)
    } else {
        DownloadManager::new_without_database(client.clone(), download_config)
    };
    // Before anything can claim a row: a crash leaves rows in `downloading`
    if let Err(e) = download_manager.recover_interrupted().await {
        warn!("{}", e);
    }
    // A pause or slow-down set before a restart keeps its end time
    if let Err(e) = download_manager.restore_bandwidth_override().await {
        warn!("Failed to restore the bandwidth override: {}", e);
    }

    let state = AppState::new(
        config,
        config_path,
        client,
        database,
        Arc::new(download_manager),
        file_watcher,
    );
    Ok(state)
}

/// Start the once-a-day anonymous usage stats check (feature 058). Sends nothing unless
/// `[usage_stats]` is on with an endpoint.
pub fn spawn_usage_stats(state: &AppState) {
    routes::system::usage_stats::spawn(state);
}

/// Read each saved Radarr/Sonarr's categories now, then every 15 minutes (feature 018, R4)
pub async fn spawn_arr_refresh(state: &AppState) {
    let Some(arr) = &state.arr else {
        return;
    };
    let port = state.api_port().await;
    let hosts = routes::system::tailscale::tailnet_first_hosts(state, None, None).await;
    arr.service.spawn_category_refresh(port, hosts);
}

// New route constructors with proper state types
fn create_putio_files_router() -> Router<AppState> {
    routes::putio::files::router()
}

fn create_putio_transfers_router() -> Router<AppState> {
    routes::putio::transfers::router()
}

fn create_local_files_router() -> Router<AppState> {
    routes::local::files::router()
}

fn create_local_queue_router() -> Router<AppState> {
    routes::local::queue::router()
}

fn create_local_downloads_router() -> Router<AppState> {
    routes::local::downloads::router()
}

fn create_local_watcher_router() -> Router<AppState> {
    routes::local::watcher::router()
}

fn create_local_workers_router() -> Router<AppState> {
    routes::local::workers::router()
}

fn create_settings_router() -> Router<AppState> {
    routes::system::settings::router()
}

fn create_stats_router() -> Router<AppState> {
    routes::system::stats::router()
}

fn create_history_router() -> Router<AppState> {
    routes::system::history::router()
}

/// Unauthenticated liveness check
///
/// GET /health
async fn health() -> axum::Json<serde_json::Value> {
    axum::Json(serde_json::json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use putio_sync_core::config::AuthConfig;

    #[tokio::test]
    async fn test_create_app() {
        // Set up minimal auth config
        let config = Config {
            auth: Some(AuthConfig::with_token("test_token".to_string())),
            ..Default::default()
        };

        let _app = create_app(config, None, None, None).await;
        // Test that app can be created without database, config path, or file watcher
    }
}
