//! Anonymous usage stats routes (feature 058, part 2)
//!
//! - GET /usage-stats - `{answer, enabled, endpoint_set, last_sent, payload}`: the exact payload this copy
//!   would send now, shown before anything is turned on
//! - PUT /usage-stats - `{enabled}`: turn the daily send on or off (saved like any setting)
//! - POST /usage-stats/reset-id - Make a new random install id
//!
//! Nothing is sent unless it is on and `[usage_stats] endpoint` names a receiver. The send runs
//! from [`spawn`], once a day, never from a request.

use super::settings::{body, update};
use crate::error::ApiError;
use crate::AppState;
use axum::{
    extract::{rejection::JsonRejection, State},
    routing::{get, post},
    Json, Router,
};
use chrono::Utc;
use putio_sync_core::config::Config;
use putio_sync_core::usage_stats::{self as stats, Inputs, Schedule};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Duration;

/// Create the usage stats router
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(show).put(set))
        .route("/reset-id", post(reset_id))
}

/// What GET answers
#[derive(Serialize)]
struct View {
    /// `unanswered`, `yes` or `no`
    answer: stats::Answer,
    /// Whether the answer is yes
    enabled: bool,
    /// Whether `PUTIO_SYNC_USAGE_STATS` decides the answer; the saved one is then ignored
    env_override: bool,
    /// Whether a receiver is configured; without one nothing is sent even when on
    endpoint_set: bool,
    /// When the receiver last accepted a send (RFC 3339), or null
    last_sent: Option<String>,
    /// The exact payload
    payload: stats::Payload,
}

#[derive(Deserialize)]
struct Settings {
    enabled: bool,
}

#[derive(Serialize)]
struct Saved {
    message: String,
    #[serde(flatten)]
    view: View,
}

fn view_of(config: &Config) -> (stats::Answer, bool) {
    (
        stats::answer(&config.usage_stats),
        !stats::endpoint(&config.usage_stats).is_empty(),
    )
}

fn settings_view(config: &Config) -> serde_json::Value {
    let (answer, endpoint_set) = view_of(config);
    serde_json::json!({
        "answer": answer,
        "enabled": answer == stats::Answer::Yes,
        "env_override": stats::env_override(),
        "endpoint_set": endpoint_set,
    })
}

fn file(state: &AppState) -> Result<PathBuf, ApiError> {
    stats::state_path(state.config_path.as_deref().map(|p| p.as_path()))
        .ok_or_else(|| ApiError::NotFound("no config folder".into()))
}

/// The counts the payload needs, read from the database and the crash folder
pub async fn inputs(state: &AppState) -> Inputs {
    let build = match &state.updates {
        Some(updates) => updates.snapshot().channel.kind(),
        None => putio_sync_update::channel::Channel::detect().kind(),
    }
    .to_string();
    let (mut downloads_7d, mut library_bytes) = (0, 0);
    if let Some(db) = &state.database {
        let since = (Utc::now() - chrono::Duration::days(7))
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        let repo = db.stats();
        downloads_7d = repo
            .get_for_range(Some(&since), None)
            .await
            .map_or(0, |(n, _, _)| n.max(0) as u64);
        library_bytes = repo.library_bytes().await.map_or(0, |b| b.max(0) as u64);
    }
    let ui = match &state.database {
        Some(db) => ui_counts(db).await,
        None => Default::default(),
    };
    let dir = putio_sync_core::crash::dir_for(state.config_path.as_deref().map(|p| p.as_path()));
    let crash_reports = tokio::task::spawn_blocking(move || {
        dir.is_some_and(|d| !putio_sync_core::crash::list(&d).is_empty())
    })
    .await
    .unwrap_or(false);
    Inputs {
        build,
        downloads_7d,
        library_bytes,
        crash_reports,
        ui,
    }
}
/// The web UI counts for the running version over the last 7 days (the shared mapping and
/// window live in `putio_sync_core::usage_stats`)
async fn ui_counts(db: &putio_sync_db::Database) -> putio_sync_core::usage_stats::UiCounts {
    use putio_sync_core::usage_stats::{ui_window_start, UiCounts, UiRow};
    let day = ui_window_start(chrono::Utc::now());
    let Ok(rows) = db.ui_usage().totals_since(&day).await else {
        return UiCounts::default();
    };
    UiCounts::from_rows(
        rows.into_iter().map(|(k, count)| UiRow {
            kind: k.kind,
            name: k.name,
            file: k.file,
            line: k.line,
            version: k.version,
            count,
        }),
        env!("CARGO_PKG_VERSION"),
    )
}

async fn current(state: &AppState) -> Result<View, ApiError> {
    let path = file(state)?;
    let config = state.config.read().await.clone();
    let inputs = inputs(state).await;
    let saved = tokio::task::spawn_blocking(move || stats::load(&path))
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    let (answer, endpoint_set) = view_of(&config);
    Ok(View {
        answer,
        enabled: answer == stats::Answer::Yes,
        env_override: stats::env_override(),
        endpoint_set,
        last_sent: saved.last_sent.clone(),
        payload: stats::payload(&config, &inputs, &saved.install_id),
    })
}

async fn show(State(state): State<AppState>) -> Result<Json<View>, ApiError> {
    Ok(Json(current(&state).await?))
}

async fn set(
    State(state): State<AppState>,
    settings: Result<Json<Settings>, JsonRejection>,
) -> Result<Json<Saved>, ApiError> {
    let settings = body(settings)?;
    let changed = update(&state, settings_view, |config| {
        config.usage_stats.enabled = Some(settings.enabled);
        Ok(())
    })
    .await?;
    if !settings.enabled {
        // Answering no deletes what was counted (feature 072)
        if let Some(db) = &state.database {
            db.ui_usage()
                .clear()
                .await
                .map_err(|e| ApiError::Internal(e.to_string()))?;
        }
        putio_sync_telemetry::global().reset_ui();
    }
    let message = super::settings::saved_message(
        "Usage stats",
        &changed,
        &["enabled"],
        "Applies within a minute",
        &[],
    );
    Ok(Json(Saved {
        message,
        view: current(&state).await?,
    }))
}

async fn reset_id(State(state): State<AppState>) -> Result<Json<Saved>, ApiError> {
    let path = file(&state)?;
    tokio::task::spawn_blocking(move || stats::reset_id(&path))
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .map_err(|e| ApiError::Internal(format!("Failed to save the new id: {e}")))?;
    Ok(Json(Saved {
        message: "New install id made.".into(),
        view: current(&state).await?,
    }))
}

/// While the answer is not yes, nothing is recorded and nothing stored may stay (feature 072):
/// turning reports off by the CLI, the config file, `PUTIO_SYNC_USAGE_STATS=0` or a restore does
/// not go through `PUT /usage-stats`. Clears the rows and the live counters once, then does
/// nothing until the answer is yes again (`cleared` is the caller's memory of that).
pub async fn clear_when_not_recording(state: &AppState, cleared: &mut bool) {
    let recording = {
        let config = state.config.read().await;
        stats::recording(&config.usage_stats)
    };
    if recording {
        *cleared = false;
        return;
    }
    if *cleared {
        return;
    }
    if let Some(db) = &state.database {
        if let Err(e) = db.ui_usage().clear().await {
            tracing::debug!("Failed to clear UI usage: {e}");
            return; // tried again next tick
        }
    }
    putio_sync_telemetry::global().reset_ui();
    *cleared = true;
}

/// Check once a minute whether the daily send is due, and send it. A no-op while usage stats
/// are off or have no endpoint.
pub fn spawn(state: &AppState) {
    let state = state.clone();
    tokio::spawn(async move {
        let mut schedule = Schedule::new(stats::random_jitter());
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut cleared = false;
        loop {
            tick.tick().await;
            clear_when_not_recording(&state, &mut cleared).await;
            let config = state.config.read().await.clone();
            let Ok(path) = file(&state) else {
                continue;
            };
            let last = if stats::sending(&config.usage_stats) {
                let path = path.clone();
                tokio::task::spawn_blocking(move || stats::load(&path).attempted_at())
                    .await
                    .ok()
                    .flatten()
            } else {
                None
            };
            let now = Utc::now();
            if !schedule.due(&config.usage_stats, last, now) {
                continue;
            }
            let inputs = inputs(&state).await;
            // Whatever happens, the next try is tomorrow plus a new random delay
            let _ = stats::send_now(&path, &config, &inputs, now, stats::default_reach()).await;
            schedule = Schedule::new(stats::random_jitter());
            // `due` arms on the next tick; `last_attempt` (saved first) holds the day
        }
    });
}
