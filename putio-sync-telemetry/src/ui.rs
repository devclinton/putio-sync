//! The fixed lists the web UI reports against (feature 072).
//!
//! These live here, below `putio-sync-core`, so metric labels and event checking share
//! one source. Anything outside a list is dropped or becomes `"other"`.

/// Pages the UI can report as opened.
pub const PAGES: &[&str] = &[
    "status",
    "active",
    "queue",
    "putio",
    "files",
    "transfers",
    "search",
    "history",
    "stats",
    "doctor",
    "library",
    "logs",
    "settings",
    "update",
    "news",
];

/// Settings sections the UI can report as opened.
pub const SECTIONS: &[&str] = &[
    "general",
    "notifications",
    "putio",
    "downloads",
    "rules",
    "integrations",
    "plugins",
    "media-server",
    "network",
    "sign-in",
    "advanced",
];

/// Features the UI can report as used.
pub const FEATURES: &[&str] = &[
    "palette_open",
    "tour_start",
    "tour_finish",
    "help_open",
    "guide_open",
    "pick_files",
    "release_search",
    "organise_run",
    "workbench_open",
    "provider_switch",
    "manual_sync",
    "clear_completed",
    "update_check",
    "crash_report_view",
];

/// Kinds of UI error.
pub const ERROR_KINDS: &[&str] = &["load", "uncaught", "rejection", "api"];

/// Error names kept as they are; any other name is reported as `"other"`.
pub const ERROR_NAMES: &[&str] = &[
    "SyntaxError",
    "TypeError",
    "ReferenceError",
    "RangeError",
    "Error",
    "other",
];

/// First path segment of every protected API route, plus `"other"`. Used as the `name` of an
/// `api` error.
pub const ROUTE_GROUPS: &[&str] = &[
    "active",
    "arr",
    "bandwidth",
    "crash-reports",
    "doctor",
    "events",
    "history",
    "hooks",
    "library",
    "listen",
    "local",
    "logs",
    "media-server",
    "organise",
    "plugins",
    "putio",
    "releases",
    "rules",
    "search",
    "settings",
    "stats",
    "status",
    "tailscale",
    "ui-events",
    "update",
    "usage-stats",
    "verify",
    "whats-new",
    "other",
];
