//! Usage and error reports from the web UI (feature 072)
//!
//! - POST /ui-events - `{"events": [...]}`, at most 8192 bytes and 20 events (413 beyond that).
//!   Every event is checked against the fixed lists; what fails is dropped. Valid events are
//!   counted in the database and `/metrics`, and errors are logged. The answer is 204 whatever
//!   was in the batch.
//!
//! Nothing is counted unless the answer to usage stats is yes. At most 60 events are counted per
//! minute per caller.

use crate::AppState;
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    routing::post,
    Extension, Router,
};
use chrono::{NaiveDate, Utc};
use putio_sync_core::ui_events::{check, UiEvent};
use putio_sync_core::usage_stats::recording;
use putio_sync_db::UsageKey;
use putio_sync_tailscale::Identity;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Largest body taken, in bytes
const MAX_BODY_BYTES: usize = 8192;
/// Most events in one batch
const MAX_EVENTS: usize = 20;
/// Most events counted per caller per window
const RATE_LIMIT: u32 = 60;
/// Length of the rate window
const RATE_WINDOW: Duration = Duration::from_secs(60);
/// Days of counts kept
const KEEP_DAYS: i64 = 8;

/// Create the UI events router
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", post(receive))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

/// The rate limit (a fixed in-memory window per caller) and the day of the last prune
#[derive(Default)]
pub struct Gate {
    inner: Mutex<GateInner>,
}

#[derive(Default)]
struct GateInner {
    window_start: Option<Instant>,
    counts: HashMap<String, u32>,
    pruned: Option<NaiveDate>,
}

impl Gate {
    /// How many of `wanted` events `caller` may count now; uses them up
    fn take(&self, caller: &str, wanted: u32, now: Instant) -> u32 {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner
            .window_start
            .is_none_or(|start| now.duration_since(start) >= RATE_WINDOW)
        {
            inner.window_start = Some(now);
            inner.counts.clear();
        }
        let used = inner.counts.entry(caller.to_string()).or_insert(0);
        let allowed = wanted.min(RATE_LIMIT.saturating_sub(*used));
        *used += allowed;
        allowed
    }

    /// Whether `today` is a day the prune has not run for yet; marks it done
    fn prune_due(&self, today: NaiveDate) -> bool {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.pruned == Some(today) {
            return false;
        }
        inner.pruned = Some(today);
        true
    }
}

async fn receive(
    State(state): State<AppState>,
    identity: Option<Extension<Identity>>,
    body: Bytes,
) -> StatusCode {
    let raw: Option<Vec<serde_json::Value>> = serde_json::from_slice::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| match v.get("events") {
            Some(serde_json::Value::Array(events)) => Some(events.clone()),
            _ => None,
        });
    let Some(raw) = raw else {
        return StatusCode::NO_CONTENT;
    };
    if raw.len() > MAX_EVENTS {
        return StatusCode::PAYLOAD_TOO_LARGE;
    }
    let recording = {
        let config = state.config.read().await;
        recording(&config.usage_stats)
    };
    if !recording {
        return StatusCode::NO_CONTENT;
    }

    let known = crate::ui::js_asset_names();
    let events: Vec<UiEvent> = raw.iter().filter_map(|e| check(e, &known)).collect();
    let caller = identity.map(|Extension(i)| i.login).unwrap_or_default();
    let allowed = state
        .ui_events
        .take(&caller, events.len() as u32, Instant::now()) as usize;

    let now = Utc::now();
    let today = now.format("%Y-%m-%d").to_string();
    let version = env!("CARGO_PKG_VERSION");
    for event in events.into_iter().take(allowed) {
        let key = match &event {
            UiEvent::Page(name) => {
                putio_sync_telemetry::ui::ui_page_view(name);
                usage_key("page", name, "", 0, version)
            }
            UiEvent::Section(name) => {
                putio_sync_telemetry::ui::ui_section_saved(name);
                usage_key("section", name, "", 0, version)
            }
            UiEvent::Feature(name) => {
                putio_sync_telemetry::ui::ui_feature_used(name);
                usage_key("feature", name, "", 0, version)
            }
            UiEvent::Error(sig) => {
                putio_sync_telemetry::ui::ui_error(&sig.kind, &sig.file);
                tracing::warn!(
                    target: "putio_sync::ui",
                    kind = %sig.kind,
                    file = %sig.file,
                    line = sig.line,
                    "{}",
                    sig.message.as_deref().unwrap_or(&sig.name)
                );
                usage_key(&sig.kind, &sig.name, &sig.file, sig.line, version)
            }
        };
        if let Some(db) = &state.database {
            if let Err(e) = db.ui_usage().add(&today, &key, 1).await {
                tracing::debug!("Failed to count a UI event: {e}");
            }
        }
    }

    if let Some(db) = &state.database {
        if state.ui_events.prune_due(now.date_naive()) {
            let cutoff = (now - chrono::Duration::days(KEEP_DAYS))
                .format("%Y-%m-%d")
                .to_string();
            if let Err(e) = db.ui_usage().prune_before(&cutoff).await {
                tracing::debug!("Failed to prune UI usage: {e}");
            }
        }
    }
    StatusCode::NO_CONTENT
}

fn usage_key(kind: &str, name: &str, file: &str, line: u32, version: &str) -> UsageKey {
    UsageKey {
        kind: kind.into(),
        name: name.into(),
        file: file.into(),
        line,
        version: version.into(),
    }
}
