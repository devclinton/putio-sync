//! The download folder guard in the API (feature 073): the `download_folder` object of
//! `GET /status`, **Check now** and **Use this folder**.

mod common;

use axum::http::{Method, StatusCode};
use common::{body_json, test_app, TestApp};
use putio_sync_core::download_folder::MARKER_FILE;
use serde_json::{json, Value};
use std::path::PathBuf;

async fn call(
    app: &TestApp,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let response = app.req(method, path, Some(&app.token), body).await;
    let status = response.status();
    (status, body_json(response).await)
}

fn folder(app: &TestApp) -> PathBuf {
    app._dir.path().to_path_buf()
}

#[tokio::test]
async fn status_shows_an_available_folder_without_reason_or_since() {
    let app = test_app().await;
    let (status, body) = call(&app, Method::POST, "/download-folder/check", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (_, body) = call(&app, Method::GET, "/status", None).await;
    let f = &body["download_folder"];
    assert_eq!(f["state"], "available", "{body}");
    assert_eq!(f["path"], folder(&app).display().to_string());
    assert!(f.get("reason").is_none(), "{f}");
    assert!(f.get("since").is_none(), "{f}");
}

#[tokio::test]
async fn check_now_shows_the_hold_and_ends_it_once_the_folder_is_fixed() {
    let app = test_app().await;
    std::fs::remove_file(folder(&app).join(MARKER_FILE)).unwrap();

    let (status, body) = call(&app, Method::POST, "/download-folder/check", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["state"], "held");
    assert_eq!(body["reason"], "marker");
    assert!(
        body["since"].as_str().is_some_and(|s| s.ends_with('Z')),
        "{body}"
    );

    let (_, status_body) = call(&app, Method::GET, "/status", None).await;
    assert_eq!(status_body["download_folder"], body);

    // Fixed by hand: Check now ends the hold at once
    putio_sync_core::setup::write_folder_marker(&folder(&app)).unwrap();
    let (_, body) = call(&app, Method::POST, "/download-folder/check", None).await;
    assert_eq!(body["state"], "available", "{body}");
}

#[tokio::test]
async fn use_this_folder_writes_the_marker_and_ends_the_hold() {
    let app = test_app().await;
    let marker = folder(&app).join(MARKER_FILE);
    std::fs::remove_file(&marker).unwrap();
    call(&app, Method::POST, "/download-folder/check", None).await;

    let (status, body) = call(&app, Method::POST, "/download-folder/confirm", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["state"], "available", "{body}");
    assert!(marker.is_file());
}

#[tokio::test]
async fn confirm_with_a_path_marks_that_folder() {
    let app = test_app().await;
    let other = tempfile::tempdir().unwrap();
    let (status, body) = call(
        &app,
        Method::POST,
        "/download-folder/confirm",
        Some(json!({"path": other.path()})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(other.path().join(MARKER_FILE).is_file());
}

#[tokio::test]
async fn confirm_never_creates_a_missing_folder() {
    let app = test_app().await;
    let missing = folder(&app).join("share").join("downloads");
    let (status, body) = call(
        &app,
        Method::POST,
        "/download-folder/confirm",
        Some(json!({"path": missing})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"], "folder_missing");
    assert!(!folder(&app).join("share").exists());
}

#[tokio::test]
async fn confirm_refuses_a_relative_path() {
    let app = test_app().await;
    let (status, body) = call(
        &app,
        Method::POST,
        "/download-folder/confirm",
        Some(json!({"path": "downloads"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[cfg(unix)]
#[tokio::test]
async fn confirm_answers_409_when_the_marker_cannot_be_written() {
    use std::os::unix::fs::PermissionsExt;
    let app = test_app().await;
    let locked = folder(&app).join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
    let (status, body) = call(
        &app,
        Method::POST,
        "/download-folder/confirm",
        Some(json!({"path": locked})),
    )
    .await;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    // Root writes anyway
    if !locked.join(MARKER_FILE).exists() {
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["error"], "not_writable");
    }
}

#[tokio::test]
async fn both_routes_need_sign_in() {
    let app = test_app().await;
    for path in ["/download-folder/check", "/download-folder/confirm"] {
        let response = app.req(Method::POST, path, None, None).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{path}");
    }
}
