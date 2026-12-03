//! Checking of events reported by the web UI (feature 072).
//!
//! Nothing here keeps free text beyond a capped error message; names outside the fixed
//! lists are dropped or become `"other"`.

use serde_json::Value;

pub use putio_sync_telemetry::ui::{
    ERROR_KINDS, ERROR_NAMES, FEATURES, PAGES, ROUTE_GROUPS, SECTIONS,
};

/// Longest error message kept, in characters.
const MAX_MESSAGE_CHARS: usize = 500;
/// Largest line number accepted.
const MAX_LINE: u64 = 1_000_000;

/// One checked UI event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiEvent {
    /// A page was opened.
    Page(String),
    /// A settings section was opened.
    Section(String),
    /// A feature was used.
    Feature(String),
    /// An error happened.
    Error(ErrorSig),
}

/// The signature of a UI error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorSig {
    /// One of [`ERROR_KINDS`].
    pub kind: String,
    /// An [`ERROR_NAMES`] entry, or for `api` errors a [`ROUTE_GROUPS`] entry.
    pub name: String,
    /// A known UI file, or `"other"`; `"api.js"` for `api` errors.
    pub file: String,
    /// Line number; for `api` errors the HTTP status (`0` for a network error).
    pub line: u32,
    /// Message cut to 500 characters.
    pub message: Option<String>,
}

fn listed(list: &[&str], name: Option<&str>) -> Option<String> {
    name.filter(|n| list.contains(n)).map(str::to_string)
}

/// Check one raw event from the browser. Returns `None` if it must be dropped.
pub fn check(raw: &Value, known_files: &[&str]) -> Option<UiEvent> {
    let name = raw.get("name").and_then(Value::as_str);
    match raw.get("type")?.as_str()? {
        "page" => listed(PAGES, name).map(UiEvent::Page),
        "section" => listed(SECTIONS, name).map(UiEvent::Section),
        "feature" => listed(FEATURES, name).map(UiEvent::Feature),
        "error" => check_error(raw, name, known_files).map(UiEvent::Error),
        _ => None,
    }
}

fn check_error(raw: &Value, name: Option<&str>, known_files: &[&str]) -> Option<ErrorSig> {
    let kind = listed(ERROR_KINDS, raw.get("kind").and_then(Value::as_str))?;
    let line = raw.get("line").and_then(Value::as_u64).unwrap_or(0);
    if line > MAX_LINE {
        return None;
    }
    let message = raw
        .get("message")
        .and_then(Value::as_str)
        .map(|m| m.chars().take(MAX_MESSAGE_CHARS).collect::<String>());
    let (name, file) = if kind == "api" {
        if line != 0 && line < 500 {
            return None;
        }
        let group = listed(ROUTE_GROUPS, name).unwrap_or_else(|| "other".into());
        (group, "api.js".to_string())
    } else {
        let name = listed(ERROR_NAMES, name).unwrap_or_else(|| "other".into());
        let file = raw
            .get("file")
            .and_then(Value::as_str)
            .filter(|f| known_files.contains(f))
            .unwrap_or("other")
            .to_string();
        (name, file)
    };
    Some(ErrorSig {
        kind,
        name,
        file,
        line: line as u32,
        message,
    })
}

/// Bucket a count of usage events: `"0"`, `"1-5"` or `"6+"`.
pub fn usage_bucket(n: u64) -> &'static str {
    match n {
        0 => "0",
        1..=5 => "1-5",
        _ => "6+",
    }
}

/// Bucket a count of errors: `"1"`, `"2-10"` or `"11+"`.
pub fn error_count_bucket(n: u64) -> &'static str {
    match n {
        0 | 1 => "1",
        2..=10 => "2-10",
        _ => "11+",
    }
}
