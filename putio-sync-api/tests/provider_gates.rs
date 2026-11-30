//! What a provider cannot do is refused up front (feature 069, step 5). The app here runs
//! on the stand-in provider, which is not Put.io: every Put.io-only call answers 501 with
//! the usual `{error}` body, the doctor skips the checks written for Put.io, and `/status`
//! says which provider is in use and what it can do. On Put.io nothing is refused.

mod common;

use axum::http::{Method, StatusCode};
use common::{body_json, test_app, test_app_with_fake};
use serde_json::{json, Value};

async fn refused(app: &common::TestApp, method: Method, path: &str, body: Option<Value>) -> String {
    let response = app.req(method.clone(), path, Some(&app.token), body).await;
    assert_eq!(
        response.status(),
        StatusCode::NOT_IMPLEMENTED,
        "{method} {path}"
    );
    let body = body_json(response).await;
    let error = body["error"].as_str().unwrap_or_default().to_string();
    assert!(
        error.contains("is not available with this provider (fake)"),
        "{method} {path}: {body}"
    );
    error
}

#[tokio::test]
async fn calls_only_putio_can_answer_are_refused_with_501() {
    let (app, _fake) = test_app_with_fake(&[("a1", "film.mkv", 10)]).await;
    let ids = json!({ "transfer_ids": [1, 2] });

    let cases: Vec<(Method, &str, Option<Value>, &str)> = vec![
        (
            Method::POST,
            "/putio/transfers/1/retry",
            None,
            "retrying a transfer",
        ),
        (
            Method::POST,
            "/putio/transfers/1/readd",
            None,
            "retrying a transfer",
        ),
        (
            Method::POST,
            "/putio/transfers/retry",
            Some(ids),
            "retrying a transfer",
        ),
        (
            Method::POST,
            "/putio/transfers/clear",
            Some(json!({ "status": "completed", "dry_run": true })),
            "clearing finished transfers",
        ),
        (
            Method::POST,
            "/putio/transfers",
            Some(json!({ "url": "magnet:?xt=urn:btih:abc", "parent_id": 7 })),
            "saving into a chosen folder",
        ),
        (
            Method::POST,
            "/putio/transfers",
            Some(json!({ "file_data": "ZDg6YW5ub3VuY2U=" })),
            "uploading",
        ),
        // The stand-in can search, but the search here is written against Put.io
        (Method::GET, "/putio/files/search?q=film", None, "search"),
        (Method::GET, "/putio/files?path=/Shows", None, "folders"),
        (
            Method::POST,
            "/putio/cleanup/empty-folders",
            Some(json!({ "dry_run": true })),
            "folders",
        ),
        (Method::POST, "/local/watcher/scan", None, "uploading"),
    ];
    for (method, path, body, feature) in cases {
        let error = refused(&app, method.clone(), path, body).await;
        assert!(
            error.to_lowercase().contains(feature),
            "{method} {path}: {error}"
        );
    }
}

#[tokio::test]
async fn what_every_provider_does_still_works() {
    let (app, _fake) = test_app_with_fake(&[("a1", "film.mkv", 10)]).await;

    let files = app.get("/putio/files").await;
    assert_eq!(files.status(), StatusCode::OK);
    let files = body_json(files).await;
    let text = files.to_string();
    assert!(text.contains("fake:a1"), "{text}");
    assert!(text.contains("film.mkv"), "{text}");

    let transfers = app.get("/putio/transfers").await;
    assert_eq!(transfers.status(), StatusCode::OK);
}

#[tokio::test]
async fn status_names_the_provider_and_what_it_can_do() {
    let (app, _fake) = test_app_with_fake(&[]).await;
    let status = body_json(app.get("/status").await).await;
    let provider = &status["provider"];
    assert_eq!(provider["name"], "fake");
    let capabilities = provider["capabilities"].as_object().unwrap();
    assert_eq!(capabilities.len(), 12);
    for (name, on) in capabilities {
        assert_eq!(on.as_bool().unwrap(), name == "search", "{name}");
    }

    let app = test_app().await;
    let status = body_json(app.get("/status").await).await;
    let provider = &status["provider"];
    assert_eq!(provider["name"], "putio");
    assert_eq!(provider["label"], "Put.io");
    let capabilities = provider["capabilities"].as_object().unwrap();
    assert_eq!(capabilities.len(), 12);
    assert!(capabilities.values().all(|on| on == true));
}

#[tokio::test]
async fn the_doctor_skips_the_checks_written_for_putio() {
    let (app, _fake) = test_app_with_fake(&[]).await;
    let response = app.post_json("/doctor/run", json!({})).await;
    assert_eq!(response.status(), StatusCode::OK);
    let report = body_json(response).await;
    let checks = report["checks"].as_array().unwrap();

    let skipped: Vec<&str> = checks
        .iter()
        .filter(|c| {
            c["status"] == "skipped" && c["summary"] == "Skipped: not available with this provider."
        })
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    for id in [
        "auth",
        "storage",
        "transfers",
        "empty_folders",
        "duplicates",
        "orphaned_torrents",
        "dead_queue_rows",
    ] {
        assert!(skipped.contains(&id), "{id} is not skipped: {skipped:?}");
    }
    // None of them is a failure, and the checks of this machine still ran
    for check in checks {
        if skipped.contains(&check["id"].as_str().unwrap()) {
            continue;
        }
        assert_ne!(
            check["summary"], "Skipped: not available with this provider.",
            "{check}"
        );
    }
    assert!(checks.len() > skipped.len(), "local checks still ran");
    assert_eq!(report["counts"]["problem"], 0, "{report}");
}
