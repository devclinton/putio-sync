//! `POST /ui-events` (feature 072): the web UI's usage and error reports are checked, counted
//! in the database and `/metrics`, and errors are logged. Nothing is counted unless the answer
//! is yes.
//!
//! The metrics and the log buffer are process-wide, so the tests take turns.

mod common;

use axum::http::{Method, StatusCode};
use common::{body_json, test_app, test_app_with, TestApp};
use putio_sync_core::logging::{init_logging, LoggingConfig};
use serde_json::{json, Value};

static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn logging() {
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        let dir = Box::leak(Box::new(tempfile::tempdir().unwrap()));
        let config = LoggingConfig {
            level: "info".to_string(),
            console_enabled: false,
            file_enabled: true,
            file_path: dir.path().join("test.log"),
            ..Default::default()
        };
        init_logging(&config).unwrap();
    });
}

async fn yes_app() -> TestApp {
    putio_sync_telemetry::global().reset_ui();
    test_app_with(|c| c.usage_stats.enabled = Some(true)).await
}

async fn post(app: &TestApp, events: Value) -> axum::response::Response {
    app.post_json("/ui-events", json!({ "events": events }))
        .await
}

async fn counted(app: &TestApp) -> u64 {
    app.db()
        .ui_usage()
        .totals_since("2000-01-01")
        .await
        .unwrap()
        .iter()
        .map(|(_, n)| n)
        .sum()
}

fn metrics() -> String {
    putio_sync_telemetry::global().encode()
}

fn pages(n: usize) -> Value {
    Value::Array(
        (0..n)
            .map(|_| json!({"type": "page", "name": "settings"}))
            .collect(),
    )
}

#[tokio::test]
async fn requires_auth() {
    let _turn = TURN.lock().await;
    let app = test_app().await;
    let res = app
        .req(
            Method::POST,
            "/ui-events",
            None,
            Some(json!({"events": []})),
        )
        .await;
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn unanswered_counts_nothing() {
    let _turn = TURN.lock().await;
    putio_sync_telemetry::global().reset_ui();
    let app = test_app().await;
    let res = post(&app, json!([{"type": "page", "name": "settings"}])).await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(counted(&app).await, 0);
    assert!(metrics().contains("putio_sync_ui_page_views_total{page=\"settings\"} 0"));
}

#[tokio::test]
async fn yes_counts_page_and_error() {
    let _turn = TURN.lock().await;
    logging();
    let app = yes_app().await;
    let res = post(
        &app,
        json!([
            {"type": "page", "name": "settings"},
            {"type": "error", "kind": "load", "name": "SyntaxError", "file": "provider.js",
             "line": 42, "message": "Unexpected token"}
        ]),
    )
    .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    let text = metrics();
    assert!(text.contains("putio_sync_ui_page_views_total{page=\"settings\"} 1"));
    assert!(text.contains("putio_sync_ui_errors_total{file=\"provider.js\",kind=\"load\"} 1"));
    assert_eq!(counted(&app).await, 2);

    let res = app.get("/logs?q=provider.js").await;
    let body = body_json(res).await;
    let lines = body["lines"].as_array().unwrap();
    let line = lines
        .iter()
        .find(|l| l["target"] == "putio_sync::ui")
        .expect("an error line");
    assert!(line.to_string().contains("provider.js") && line.to_string().contains("42"));
}

#[tokio::test]
async fn mixed_batch_counts_valid_events_only() {
    let _turn = TURN.lock().await;
    let app = yes_app().await;
    let res = post(
        &app,
        json!([{"type": "page", "name": "settings"}, {"type": "page", "name": "login"}]),
    )
    .await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(counted(&app).await, 1);
}

#[tokio::test]
async fn oversized_batch_is_refused() {
    let _turn = TURN.lock().await;
    let app = yes_app().await;
    assert_eq!(
        post(&app, pages(21)).await.status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let big = json!([{"type": "error", "kind": "load", "message": "x".repeat(9000)}]);
    assert_eq!(
        post(&app, big).await.status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(counted(&app).await, 0);
}

#[tokio::test]
async fn rate_limit_caps_at_60_per_minute() {
    let _turn = TURN.lock().await;
    let app = yes_app().await;
    for _ in 0..4 {
        assert_eq!(post(&app, pages(20)).await.status(), StatusCode::NO_CONTENT);
    }
    assert_eq!(counted(&app).await, 60);
}

#[tokio::test]
async fn answer_no_clears_counts() {
    let _turn = TURN.lock().await;
    let app = yes_app().await;
    post(&app, pages(3)).await;
    assert_eq!(counted(&app).await, 3);
    let res = app
        .req(
            Method::PUT,
            "/usage-stats",
            Some(&app.token),
            Some(json!({"enabled": false})),
        )
        .await;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(counted(&app).await, 0);
    assert!(metrics().contains("putio_sync_ui_page_views_total{page=\"settings\"} 0"));
}

#[tokio::test]
async fn old_days_are_pruned_once_a_day() {
    let _turn = TURN.lock().await;
    let app = yes_app().await;
    let key = putio_sync_db::UsageKey {
        kind: "page".into(),
        name: "settings".into(),
        file: String::new(),
        line: 0,
        version: "0".into(),
    };
    app.db()
        .ui_usage()
        .add("2000-01-01", &key, 5)
        .await
        .unwrap();
    post(&app, pages(1)).await;
    assert_eq!(counted(&app).await, 1);
}

/// Every `.js` file under `dir`, with the translation files left out
fn js_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "i18n") {
                js_files(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "js") {
            out.push(path);
        }
    }
}

/// Each feature name the UI reports is one the daemon counts, so nothing is dropped silently.
#[test]
fn feature_names_match_server_list() {
    use putio_sync_core::ui_events::FEATURES;
    let mut files = Vec::new();
    js_files(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui"),
        &mut files,
    );
    let mut found = 0;
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for call in text.split("putioReport").skip(1) {
            let call: String = call.chars().take(120).collect();
            let compact: String = call.chars().filter(|c| !c.is_whitespace()).collect();
            if !compact.contains("type:\"feature\"") {
                continue;
            }
            let rest = compact
                .split("name:\"")
                .nth(1)
                .expect("feature report without a name");
            let name = rest.split('"').next().unwrap();
            assert!(
                FEATURES.contains(&name),
                "{} reports unknown feature {name}",
                file.display()
            );
            found += 1;
        }
    }
    assert!(found >= 10, "only {found} feature reports found");
}

#[tokio::test]
async fn counts_are_cleared_once_when_not_recording_by_any_path() {
    use putio_sync_api::routes::system::usage_stats::clear_when_not_recording;
    let _turn = TURN.lock().await;
    logging();
    let app = yes_app().await;
    let res = post(&app, json!([{"type": "page", "name": "settings"}])).await;
    assert_eq!(res.status(), StatusCode::NO_CONTENT);
    assert_eq!(counted(&app).await, 1);

    // Still yes: nothing is cleared
    let mut cleared = false;
    clear_when_not_recording(&app.state, &mut cleared).await;
    assert_eq!(counted(&app).await, 1);
    assert!(!cleared);

    // The answer goes to no by the config (as the CLI or a restore does), not by PUT
    app.state.config.write().await.usage_stats.enabled = Some(false);
    clear_when_not_recording(&app.state, &mut cleared).await;
    assert_eq!(counted(&app).await, 0);
    assert!(cleared);

    // Once cleared it does not touch the table again: a row added now stays until yes returns
    let key = putio_sync_db::UsageKey {
        kind: "page".into(),
        name: "settings".into(),
        file: String::new(),
        line: 0,
        version: env!("CARGO_PKG_VERSION").into(),
    };
    app.db()
        .ui_usage()
        .add("2099-01-01", &key, 1)
        .await
        .unwrap();
    clear_when_not_recording(&app.state, &mut cleared).await;
    assert_eq!(counted(&app).await, 1);

    // Yes again re-arms it
    app.state.config.write().await.usage_stats.enabled = Some(true);
    clear_when_not_recording(&app.state, &mut cleared).await;
    assert!(!cleared);
}
