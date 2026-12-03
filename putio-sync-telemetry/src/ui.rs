//! The fixed lists the web UI reports against (feature 072).
//!
//! These live here, below `putio-sync-core`, so metric labels and event checking share
//! one source. Anything outside a list is dropped or becomes `"other"`.

use crate::{global, Telemetry};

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

impl Telemetry {
    /// Count a page the UI opened.
    pub fn ui_page_view(&self, page: &str) {
        self.ui_page_views.with_label_values(&[page]).inc();
    }

    /// Count a settings section the UI saved.
    pub fn ui_section_saved(&self, section: &str) {
        self.ui_settings_saved.with_label_values(&[section]).inc();
    }

    /// Count a feature the UI used.
    pub fn ui_feature_used(&self, feature: &str) {
        self.ui_features_used.with_label_values(&[feature]).inc();
    }

    /// Count a UI error by kind and the shipped script it came from. The caller keeps `file`
    /// to a shipped asset name or `"other"`.
    pub fn ui_error(&self, kind: &str, file: &str) {
        self.ui_errors.with_label_values(&[kind, file]).inc();
    }

    /// Set all four UI families back to zero (usage stats turned off or data cleared).
    pub fn reset_ui(&self) {
        self.ui_page_views.reset();
        self.ui_settings_saved.reset();
        self.ui_features_used.reset();
        self.ui_errors.reset();
        self.zero_init_ui();
    }

    /// Start the page, section and feature series at zero. Errors have no zero series: the
    /// `file` label is open.
    pub(crate) fn zero_init_ui(&self) {
        for page in PAGES {
            self.ui_page_views.with_label_values(&[page]);
        }
        for section in SECTIONS {
            self.ui_settings_saved.with_label_values(&[section]);
        }
        for feature in FEATURES {
            self.ui_features_used.with_label_values(&[feature]);
        }
    }
}

/// Count a page view on the global instance.
pub fn ui_page_view(page: &str) {
    global().ui_page_view(page);
}

/// Count a saved settings section on the global instance.
pub fn ui_section_saved(section: &str) {
    global().ui_section_saved(section);
}

/// Count a used feature on the global instance.
pub fn ui_feature_used(feature: &str) {
    global().ui_feature_used(feature);
}

/// Count a UI error on the global instance.
pub fn ui_error(kind: &str, file: &str) {
    global().ui_error(kind, file);
}
