//! Configuration assistant routes (feature 015)
//!
//! - GET  /settings/assistant - What each setting affects, what applies live, the
//!   defaults of each group and the risks of the running config
//! - GET  /settings/export - The settings as a TOML file, without credentials or `[arr]`
//! - POST /settings/import - Preview or apply a settings file over the current settings
//!
//! The group previews (`POST /settings/{group}/preview`) are in `settings.rs`, next to
//! the PUTs they share their code with.

use super::settings::{body, groups, invalid, AppState};
use crate::error::ApiError;
use axum::{
    extract::{rejection::JsonRejection, State},
    http::header,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use putio_sync_core::assistant::{self, Change, Risk};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Largest settings file an import accepts
const MAX_IMPORT: usize = 1024 * 1024;

/// What a save or an import would do
#[derive(Debug, Default, Serialize)]
pub struct Preview {
    /// Whether the save would be accepted
    pub valid: bool,
    /// Why it would be refused: the text the save returns as 400
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The fields that would change
    pub changes: Vec<Change>,
    /// When the live fields apply; empty when none apply live
    pub when: &'static str,
    /// Risky combinations in the config the save would give
    pub risks: Vec<Risk>,
    /// Import only: keys the config does not know, or old spellings
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unknown: Option<Vec<putio_sync_core::config_lint::ConfigWarning>>,
    /// Import only: parts of the file that were left out (credentials, `[arr]`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ignored: Option<Vec<String>>,
    /// Import only: the file adds a command, an ffmpeg path or a plugins folder, so applying
    /// it needs `confirm_exec: true`
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub needs_confirm_exec: bool,
    /// Import apply only: what was done
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl Preview {
    /// A save that would be refused for `error`
    pub fn refused(error: ApiError, when: &'static str) -> Self {
        Preview {
            error: Some(reason(error)),
            when,
            ..Preview::default()
        }
    }
}

fn reason(error: ApiError) -> String {
    match error {
        ApiError::BadRequest(message) => message,
        other => other.to_string(),
    }
}

/// What each field of each group affects, in plain words. The test in
/// `tests/settings_assistant.rs` checks every field of every group view has an entry.
const AFFECTS: &[(&str, &[(&str, &str)])] = &[
    (
        "download",
        &[
            ("workers", "How many files download at the same time"),
            (
                "target_directory",
                "Where downloads are saved on this machine",
            ),
            (
                "buffer_size_mb",
                "Memory used per download while writing to disk",
            ),
            (
                "on_existing",
                "What happens when a file is already in the download folder",
            ),
            (
                "delete_after_download",
                "Deletes the file from Put.io once it is downloaded",
            ),
            (
                "resume_enabled",
                "Continues interrupted downloads instead of starting over",
            ),
            (
                "chunk_size_mb",
                "Ignored: downloads stream and resume, never in chunks",
            ),
            (
                "progress_style",
                "How the command line shows download progress",
            ),
            ("sort_order", "Which files download first"),
            ("reverse_sort", "Reverses the download order"),
            (
                "whitelist_patterns",
                "Only files matching these patterns download",
            ),
            (
                "blacklist_patterns",
                "Files matching these patterns are skipped",
            ),
            ("blocked_extensions", "File types that never download"),
            (
                "bandwidth_limit_bytes_per_sec",
                "Caps total download speed outside the schedule; empty is no cap",
            ),
            (
                "bandwidth_schedule",
                "Speed limits by time and day, in the daemon's local time; first match wins",
            ),
            (
                "slow_limit_bytes_per_sec",
                "The speed \"Slow for 1 hour\" uses",
            ),
            ("max_retries", "How often a failed download is tried again"),
            (
                "retry_initial_delay_secs",
                "Wait before the first retry; it doubles each time",
            ),
            (
                "min_free_space_mb",
                "New downloads wait while the download folder has less free space than this",
            ),
            (
                "windows",
                "Hours downloads may run in, per weekday, in the daemon's local time; empty is always",
            ),
            (
                "pause_free_space_mb",
                "Every download pauses while the download folder has less free space than this; 0 is off",
            ),
            (
                "resume_free_space_mb",
                "A free-space pause ends at this much free space; 0 is 1024 MB above the pause level",
            ),
            (
                "delete_empty_folders",
                "Removes Put.io folders left empty after a delete",
            ),
            (
                "verify",
                "Checks each download against Put.io's CRC32 or size before it is finished",
            ),
            (
                "require_folder_marker",
                "Holds downloads until the download folder has its .putio-sync-folder file, so an unmounted share is never filled",
            ),
            (
                "layout",
                "Which folder and name a download gets inside the download folder; Radarr's and Sonarr's files keep theirs",
            ),
            (
                "verify_max_redownloads",
                "How often a file that does not match is downloaded again before it fails",
            ),
            (
                "verify_read_limit_mb_per_sec",
                "How fast a verify run reads files from disk",
            ),
            (
                "verify_follow_bandwidth_pause",
                "Makes a verify run wait while downloads are paused",
            ),
        ],
    ),
    (
        "watcher",
        &[
            (
                "enabled",
                "Uploads torrent and magnet files dropped in the watch folders",
            ),
            ("paths", "Folders scanned for torrent and magnet files"),
            (
                "refresh_cycle",
                "Seconds between scans of the watch folders",
            ),
            (
                "parent_folder_id",
                "Put.io folder the transfers are added to",
            ),
            (
                "archive_directory",
                "Where uploaded torrent files are moved",
            ),
            (
                "delete_after_upload",
                "Deletes torrent files once uploaded instead of keeping them",
            ),
        ],
    ),
    (
        "cleanup",
        &[
            ("enabled", "Runs the daily removal of empty Put.io folders"),
            ("run_at", "Time of day the cleanup runs"),
            (
                "min_age_hours",
                "Folders newer than this are kept, so new transfers are safe",
            ),
            (
                "nested",
                "Also removes folders that hold only empty folders",
            ),
            (
                "keep_patterns",
                "Folders matching these, and what is inside them, are never removed",
            ),
        ],
    ),
    (
        "storage",
        &[
            (
                "warn_free_percent",
                "Warns when less than this percent of Put.io is free",
            ),
            (
                "target_free_percent",
                "Freeing space deletes old downloaded files until this percent is free",
            ),
            (
                "auto_free",
                "Frees space once a day when below the warning level",
            ),
            ("run_at", "Time of day the automatic free-up runs"),
            (
                "budget_enabled",
                "Deletes the oldest downloaded files from Put.io to stay under the budget; off by default",
            ),
            (
                "budget_used_percent",
                "The share of the Put.io account the storage budget keeps it under",
            ),
        ],
    ),
    (
        "hooks",
        &[(
            "hooks",
            "Commands and webhooks run on download, transfer, sync and storage events",
        )],
    ),
    (
        "pipeline",
        &[
            (
                "concurrency",
                "How many items run their processing steps at once",
            ),
            (
                "optional_retries",
                "Seconds to wait before each retry of a failing optional step; the step is given up after the last",
            ),
            (
                "staging",
                "Whether a watch-folder download is kept out of sight until its steps are done: auto, on or off",
            ),
            (
                "history_days",
                "Days History keeps each finished item's step timeline; step output is cleared after a day",
            ),
        ],
    ),
    (
        "plugins",
        &[
            ("plugins_dir", "Folder of Lua plugins; empty for plugins next to the config"),
            (
                "plugins",
                "Lua plugins: which run, their settings and the hosts they may contact",
            ),
            (
                "plugin_registry",
                "Whether More plugins lists the plugin registry, and the registry's address",
            ),
        ],
    ),
    (
        "network",
        &[
            (
                "api_bind",
                "Addresses the API and web UI listen on (under daemon, moves when saved)",
            ),
            (
                "metrics_bind",
                "Addresses /metrics listens on (under daemon, moves when saved)",
            ),
        ],
    ),
    (
        "subtitles",
        &[
            (
                "languages",
                "Subtitle languages to save next to each video, in order; empty turns subtitles off",
            ),
            (
                "excluded_categories",
                "Download categories (the first folder) that get no subtitles",
            ),
            (
                "transcription",
                "Optional speech-to-text server that writes subtitles when none can be found",
            ),
            (
                "mode",
                "Where subtitles come from: download only, download then transcribe (default), transcribe only, or both",
            ),
            (
                "category_modes",
                "A different mode for a download category, such as radarr = download_only",
            ),
            (
                "language_modes",
                "A different mode for one language; it wins over the category and the global mode",
            ),
            (
                "min_confidence",
                "OpenSubtitles matches scoring below this (0 to 100) are not saved",
            ),
            (
                "opensubtitles",
                "OpenSubtitles API key and optional login; empty key turns OpenSubtitles off",
            ),
        ],
    ),
    (
        "search",
        &[
            (
                "kind",
                "Which program serves the feed, Prowlarr or Jackett; it only picks the name shown and the address hint",
            ),
            (
                "url",
                "The Torznab feed that release search asks; empty turns release search off",
            ),
            (
                "api_key",
                "The search server's API key, sent to that server only",
            ),
            (
                "timeout_secs",
                "How long a search or a .torrent fetch waits for the search server",
            ),
            ("limit", "How many results one search shows"),
        ],
    ),
    (
        "translation",
        &[
            (
                "kind",
                "How missing subtitle languages are translated: none, chat (an OpenAI-compatible model) or callback (your own API)",
            ),
            (
                "excluded_categories",
                "Download categories (the first folder) that get no translation",
            ),
            (
                "chat",
                "Chat server base URL, model name and optional API key",
            ),
            (
                "callback",
                "Your translation service URL, the address it reaches putio-sync at, and its headers",
            ),
        ],
    ),
    (
        "putio",
        &[(
            "app_id",
            "Put.io app ID that turns on linking with a code at put.io/link",
        )],
    ),
    (
        "tailscale",
        &[
            (
                "tailnet_only",
                "Listens on the Tailscale address only, so the LAN can't reach the API (daemon, applies when saved)",
            ),
            (
                "identity_sign_in",
                "Lets allowed Tailscale users in without the API token",
            ),
            (
                "allowed_users",
                "Tailscale logins that may sign in this way",
            ),
            ("socket", "Where tailscaled's socket is; empty for the default"),
        ],
    ),
    (
        "logging",
        &[
            ("level", "How much detail the logs hold"),
            (
                "file_enabled",
                "Writes logs to a file as well as the console",
            ),
            ("file_path", "Where the log file is written"),
            ("console_enabled", "Writes logs to the console"),
            (
                "console_format",
                "Console log layout: text for people, JSON for tools",
            ),
            (
                "module_filters",
                "Per-module log levels, such as putio_sync_client=debug",
            ),
            (
                "buffer_lines",
                "How many recent lines the Logs page keeps in memory",
            ),
        ],
    ),
    (
        "notifications",
        &[
            (
                "enabled",
                "Sends a notification when downloads finish or fail",
            ),
            ("backend", "How notifications are sent"),
            ("webhook_url", "Where webhook notifications are posted"),
            ("email", "Not used; email is sent from smtp"),
            (
                "smtp",
                "Emails the chosen events through your mail server, grouping repeats",
            ),
            ("smtp_status", "What the email channel has sent; read-only"),
        ],
    ),
    (
        "precheck",
        &[
            ("enabled", "Checks releases before they are added to Put.io"),
            (
                "dry_run",
                "Logs what the check would refuse without refusing it",
            ),
            ("min_size_mb", "Releases smaller than this are refused"),
            (
                "allow_archives",
                "Allows releases that hold archives such as RAR",
            ),
            (
                "magnet_lookup",
                "Looks up magnet links in caches to see their files",
            ),
            ("lookup_timeout_secs", "How long a cache lookup may take"),
            (
                "hold_magnet_secs",
                "How long a magnet waits for its file list",
            ),
            (
                "hold_retry_secs",
                "Wait between tries while a magnet is held",
            ),
            ("first_lookup_secs", "Wait before the first cache lookup"),
            ("caches", "Caches asked for a magnet's file list"),
            (
                "categories",
                "Different rules per Sonarr or Radarr category",
            ),
            ("watch", "Different rules per watch folder"),
        ],
    ),
];

/// Routes merged into the `/settings` router
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/assistant", get(get_assistant))
        .route("/export", get(export_settings))
        .route("/import", post(import_settings))
}

#[derive(Debug, Serialize)]
struct GroupHelp {
    affects: BTreeMap<&'static str, &'static str>,
    live: &'static [&'static str],
    when: &'static str,
    defaults: serde_json::Value,
}

#[derive(Debug, Serialize)]
struct AssistantResponse {
    groups: BTreeMap<&'static str, GroupHelp>,
    risks: Vec<Risk>,
}

/// GET /settings/assistant
async fn get_assistant(State(state): State<AppState>) -> Json<AssistantResponse> {
    let config = state.config.read().await.clone();
    let groups = groups(&state, &config)
        .into_iter()
        .map(|g| {
            let affects = AFFECTS
                .iter()
                .find(|(key, _)| *key == g.key)
                .map(|(_, fields)| fields.iter().copied().collect())
                .unwrap_or_default();
            let help = GroupHelp {
                affects,
                live: g.live,
                when: g.when,
                defaults: g.defaults,
            };
            (g.key, help)
        })
        .collect();
    Json(AssistantResponse {
        groups,
        risks: assistant::risks(&config),
    })
}

/// GET /settings/export
async fn export_settings(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    let text = assistant::export_toml(&*state.config.read().await).map_err(invalid)?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"putio-sync-settings.toml\"",
            ),
        ],
        text,
    ))
}

#[derive(Debug, Deserialize)]
struct ImportBody {
    toml: String,
    #[serde(default)]
    apply: bool,
    /// The person confirmed that the file may change what the daemon runs
    #[serde(default)]
    confirm_exec: bool,
}

/// The settings group a config section belongs to, for what applies live
fn group_of(section: &str) -> &str {
    match section {
        "watch" => "watcher",
        "plugins_dir" | "plugin_registry" => "plugins",
        other => other,
    }
}

/// POST /settings/import
async fn import_settings(
    State(state): State<AppState>,
    request: Result<Json<ImportBody>, JsonRejection>,
) -> Result<Json<Preview>, ApiError> {
    let request = body(request)?;
    if request.toml.len() > MAX_IMPORT {
        return Err(ApiError::BadRequest(
            "The settings file is larger than 1 MB.".to_string(),
        ));
    }

    // The write lock is held from the merge to the save when applying, so a save in
    // between cannot be lost
    let config = state.config.write().await;
    let imported = assistant::import(&config, &request.toml).map_err(invalid)?;
    let live: BTreeMap<_, _> = groups(&state, &config)
        .into_iter()
        .map(|g| (g.key, g.live))
        .collect();
    // A loaded config has its paths expanded; the import's are too, so compare like that
    let mut current = config.clone();
    let _ = current.expand_paths();
    let mut changes = assistant::diff(&current, &imported.config).map_err(invalid)?;
    for change in &mut changes {
        // A top-level key (`hooks`, `plugins`, `plugins_dir`) is its own field
        let (section, field) = change
            .key
            .split_once('.')
            .unwrap_or((&change.key, &change.key));
        let field = field.split('.').next().unwrap_or_default();
        // `[plugin_registry]` is one field of the plugins group
        let field = if section == "plugin_registry" {
            section
        } else {
            field
        };
        change.live = live
            .get(group_of(section))
            .is_some_and(|fields| fields.contains(&field));
    }
    let runs_code = !assistant::exec_risks(&current, &imported.config).is_empty();
    let mut preview = Preview {
        valid: true,
        risks: assistant::risks_between(&current, &imported.config),
        needs_confirm_exec: runs_code,
        unknown: Some(imported.unknown),
        ignored: Some(imported.ignored),
        ..Preview::default()
    };
    if let Err(e) = imported.config.validate() {
        if request.apply {
            return Err(invalid(e));
        }
        preview.valid = false;
        preview.error = Some(reason(invalid(e)));
    }

    if request.apply && runs_code && !request.confirm_exec {
        return Err(ApiError::BadRequest(
            "This file adds or changes a hook command, the ffmpeg path or the plugins folder, which run code as the app's user. Send confirm_exec: true to import it."
                .to_string(),
        ));
    }

    if request.apply && preview.valid {
        let candidate = imported.config;
        if let Some(ref path) = state.config_path {
            candidate
                .save_keeping_file_credentials(path.as_ref())
                .map_err(|e| ApiError::InternalError(format!("Failed to persist config: {}", e)))?;
        }
        drop(config);
        state
            .hub
            .publish(candidate.clone(), putio_sync_core::config_hub::Source::Api);
        crate::live::apply_config(&state, candidate).await;
        tracing::info!(changes = changes.len(), "settings imported");

        let restart: Vec<&str> = changes
            .iter()
            .filter(|c| !c.live)
            .map(|c| c.key.as_str())
            .collect();
        preview.message = Some(match changes.len() {
            0 => "Nothing to import; the settings already match.".to_string(),
            n => {
                let mut message =
                    format!("Imported {} change{}.", n, if n == 1 { "" } else { "s" });
                if !restart.is_empty() {
                    message.push_str(&format!(" Needs a restart: {}.", restart.join(", ")));
                }
                message
            }
        });
    }
    preview.changes = changes;
    Ok(Json(preview))
}
