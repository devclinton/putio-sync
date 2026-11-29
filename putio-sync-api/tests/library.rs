//! Library check routes (feature 063): read, refresh and the fixes

mod common;

use axum::http::{Method, StatusCode};
use common::{body_json, test_app, test_app_with, TestApp};
use putio_sync_db::models::{DownloadStatus, QueueStatus};
use serde_json::{json, Value};
use std::path::PathBuf;

fn entry(id: i64, name: &str, size: usize) -> Value {
    json!({ "id": id, "name": name, "size": size, "file_type": "VIDEO", "parent_id": 0,
        "is_folder": false, "is_shared": false })
}

/// Mock the sign-in probe and a root folder holding `files`
async fn putio(app: &mut TestApp, files: Vec<Value>) -> Vec<mockito::Mock> {
    let account = app
        .putio
        .mock("GET", "/account/info")
        .with_header("content-type", "application/json")
        .with_body(
            json!({ "status": "OK", "info": { "user_id": 1, "username": "u",
                "mail": "u@example.com", "account_active": true,
                "disk": { "size": 1000, "used": 10, "avail": 990 } } })
            .to_string(),
        )
        .create_async()
        .await;
    let root = json!({ "id": 0, "name": "root", "size": 0, "file_type": "FOLDER",
        "parent_id": -1, "is_folder": true });
    let listing = app
        .mock_files_list(0, json!({ "status": "OK", "files": files, "parent": root }))
        .await;
    vec![account, listing]
}

async fn target(app: &TestApp) -> PathBuf {
    app.state
        .config
        .read()
        .await
        .download
        .target_directory
        .clone()
}

/// Write `bytes` into the download folder and record it as the completed download of `id`
async fn downloaded(app: &TestApp, id: i64, name: &str, bytes: &[u8], recorded: usize) {
    let path = target(app).await.join(name);
    std::fs::write(&path, bytes).unwrap();
    app.db()
        .downloads()
        .insert(
            id,
            name,
            recorded as i64,
            &path.to_string_lossy(),
            DownloadStatus::Completed,
        )
        .await
        .unwrap();
}

async fn refreshed(app: &TestApp) -> Value {
    let response = app.post_json("/library/refresh", json!({})).await;
    assert_eq!(response.status(), StatusCode::OK);
    body_json(response).await["snapshot"].clone()
}

async fn fix(app: &TestApp, body: Value) -> (StatusCode, Value) {
    let response = app.post_json("/library/fix", body).await;
    let status = response.status();
    (status, body_json(response).await)
}

fn keys(snapshot: &Value) -> Vec<&str> {
    snapshot["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["key"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn needs_a_token() {
    let app = test_app().await;
    for (method, path) in [
        (Method::GET, "/library"),
        (Method::POST, "/library/refresh"),
        (Method::POST, "/library/fix"),
    ] {
        let response = app.req(method, path, None, None).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{path}");
    }
}

#[tokio::test]
async fn reading_calls_nothing_and_a_refresh_changes_nothing() {
    let mut app = test_app().await;
    let mut mocks = putio(&mut app, vec![entry(10, "movie.mkv", 7)]).await;
    let listing = mocks.pop().unwrap();

    let response = app.get("/library").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(body_json(response).await["snapshot"].is_null());
    let listing = listing.expect(0);
    listing.assert_async().await;

    let snapshot = refreshed(&app).await;
    assert_eq!(keys(&snapshot), ["not_downloaded:10"]);
    assert_eq!(snapshot["rows"][0]["fix"], "download");
    assert_eq!(snapshot["counts"]["not_downloaded"], 1);
    assert_eq!(snapshot["complete"], true);
    // The page reads the same comparison, with no new listing
    let again = body_json(app.get("/library").await).await["snapshot"].clone();
    assert_eq!(again["taken_at"], snapshot["taken_at"]);
    listing.expect(1).assert_async().await;
    // Comparing queued and recorded nothing
    assert!(app.db().queue().get_all().await.unwrap().is_empty());
    assert!(app.db().downloads().completed().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_refresh_that_cannot_reach_put_io_is_a_503() {
    let mut app = test_app().await;
    app.putio
        .mock("GET", "/account/info")
        .with_status(401)
        .create_async()
        .await;
    let response = app.post_json("/library/refresh", json!({})).await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(body_json(app.get("/library").await).await["snapshot"].is_null());
}

#[tokio::test]
async fn bad_fix_requests_are_refused() {
    let mut app = test_app().await;
    let _mocks = putio(&mut app, vec![entry(10, "movie.mkv", 7)]).await;
    let item = json!(["not_downloaded:10"]);

    // No comparison yet
    let (status, _) = fix(&app, json!({ "fix": "download", "items": item })).await;
    assert_eq!(status, StatusCode::CONFLICT);
    refreshed(&app).await;

    let many: Vec<String> = (0..201).map(|n| format!("not_downloaded:{n}")).collect();
    for body in [
        json!({ "fix": "shred", "items": item }),
        json!({ "fix": "open_arr", "items": item }),
        json!({ "fix": "download", "items": [] }),
        json!({ "fix": "download", "items": many }),
        json!({ "fix": "delete_putio", "items": item }),
        json!({ "fix": "delete_putio", "items": item, "confirm": false }),
        json!({ "items": item }),
    ] {
        let (status, _) = fix(&app, body.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    }
    assert!(app.db().queue().get_all().await.unwrap().is_empty());
}

#[tokio::test]
async fn download_queues_the_file_and_drops_the_row() {
    let mut app = test_app().await;
    let _mocks = putio(
        &mut app,
        vec![entry(10, "movie.mkv", 7), entry(11, "b.mkv", 7)],
    )
    .await;
    let _file = app
        .mock_file(
            10,
            json!({ "status": "OK", "file": entry(10, "movie.mkv", 7) }),
        )
        .await;
    refreshed(&app).await;

    // A key of another kind, an unknown key and a repeat are passed over
    let (status, body) = fix(
        &app,
        json!({ "fix": "download",
            "items": ["not_downloaded:10", "not_downloaded:10", "not_downloaded:99"] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["done"], json!(["not_downloaded:10"]));
    assert_eq!(body["skipped"][0]["key"], "not_downloaded:99");
    assert_eq!(keys(&body["snapshot"]), ["not_downloaded:11"]);
    let queued = app.db().queue().get_by_file_id(10).await.unwrap().unwrap();
    assert_eq!(queued.status, "pending");
    assert!(app.db().queue().get_by_file_id(11).await.unwrap().is_none());

    // The row is gone from the comparison, so asking again does nothing
    let (_, body) = fix(
        &app,
        json!({ "fix": "download", "items": ["not_downloaded:10"] }),
    )
    .await;
    assert_eq!(body["done"], json!([]));
    assert_eq!(body["skipped"][0]["key"], "not_downloaded:10");
}

#[tokio::test]
async fn a_fix_of_another_kind_does_not_apply_to_a_row() {
    let mut app = test_app().await;
    let _mocks = putio(&mut app, vec![entry(10, "movie.mkv", 7)]).await;
    let delete = app
        .putio
        .mock("POST", "/files/delete")
        .expect(0)
        .create_async()
        .await;
    refreshed(&app).await;
    let (status, body) = fix(
        &app,
        json!({ "fix": "delete_putio", "items": ["not_downloaded:10"], "confirm": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["done"], json!([]));
    assert_eq!(body["skipped"][0]["key"], "not_downloaded:10");
    delete.assert_async().await;
}

#[tokio::test]
async fn requeue_retries_a_failed_row_and_downloads_a_short_file_again() {
    let mut app = test_app().await;
    let _mocks = putio(
        &mut app,
        vec![entry(10, "failed.mkv", 7), entry(11, "short.mkv", 7)],
    )
    .await;
    app.seed_queue(&[(10, "failed.mkv", QueueStatus::Failed)])
        .await;
    downloaded(&app, 11, "short.mkv", b"123", 7).await;

    let snapshot = refreshed(&app).await;
    assert_eq!(
        keys(&snapshot),
        ["incomplete:10", "incomplete:11"],
        "{snapshot}"
    );
    assert_eq!(snapshot["rows"][0]["reason"], "queue_failed");
    assert_eq!(snapshot["rows"][1]["reason"], "wrong_size");

    let (status, body) = fix(
        &app,
        json!({ "fix": "requeue", "items": ["incomplete:10", "incomplete:11"] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["done"], json!(["incomplete:10", "incomplete:11"]));
    for id in [10, 11] {
        let row = app.db().queue().get_by_file_id(id).await.unwrap().unwrap();
        assert_eq!(row.status, "pending", "{id}");
    }
    assert!(keys(&body["snapshot"]).is_empty());
}

/// Delete-after-download on, and file 10 downloaded whole but still on Put.io
async fn left_behind() -> (TestApp, Vec<mockito::Mock>) {
    let mut app = test_app_with(|config| config.download.delete_after_download = true).await;
    let mocks = putio(&mut app, vec![entry(10, "movie.mkv", 7)]).await;
    downloaded(&app, 10, "movie.mkv", b"1234567", 7).await;
    (app, mocks)
}

#[tokio::test]
async fn delete_needs_confirm_then_deletes_only_what_is_safe() {
    let (mut app, _mocks) = left_behind().await;
    let snapshot = refreshed(&app).await;
    assert_eq!(keys(&snapshot), ["left_on_putio:10"], "{snapshot}");
    assert_eq!(snapshot["rows"][0]["fix"], "delete_putio");

    let unconfirmed = app
        .putio
        .mock("POST", "/files/delete")
        .expect(0)
        .create_async()
        .await;
    let (status, _) = fix(
        &app,
        json!({ "fix": "delete_putio", "items": ["left_on_putio:10"] }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    unconfirmed.assert_async().await;
    unconfirmed.remove_async().await;

    let delete = app
        .putio
        .mock("POST", "/files/delete")
        .with_header("content-type", "application/json")
        .with_body(r#"{"status":"OK"}"#)
        .expect(1)
        .create_async()
        .await;
    let (status, body) = fix(
        &app,
        json!({ "fix": "delete_putio", "items": ["left_on_putio:10"], "confirm": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["done"], json!(["left_on_putio:10"]));
    assert!(keys(&body["snapshot"]).is_empty());
    delete.assert_async().await;
    // The local file stays
    assert!(target(&app).await.join("movie.mkv").exists());
}

#[tokio::test]
async fn delete_is_skipped_when_the_local_file_changed_since_the_comparison() {
    let (mut app, _mocks) = left_behind().await;
    refreshed(&app).await;
    let delete = app
        .putio
        .mock("POST", "/files/delete")
        .expect(0)
        .create_async()
        .await;

    std::fs::remove_file(target(&app).await.join("movie.mkv")).unwrap();
    let (status, body) = fix(
        &app,
        json!({ "fix": "delete_putio", "items": ["left_on_putio:10"], "confirm": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["done"], json!([]));
    assert_eq!(body["skipped"][0]["key"], "left_on_putio:10");
    delete.assert_async().await;
    // Still listed: nothing was done about it
    assert_eq!(keys(&body["snapshot"]), ["left_on_putio:10"]);
}

#[tokio::test]
async fn delete_is_skipped_while_the_file_is_queued_again() {
    let (mut app, _mocks) = left_behind().await;
    refreshed(&app).await;
    let delete = app
        .putio
        .mock("POST", "/files/delete")
        .expect(0)
        .create_async()
        .await;
    app.seed_queue(&[(10, "movie.mkv", QueueStatus::Pending)])
        .await;
    let (_, body) = fix(
        &app,
        json!({ "fix": "delete_putio", "items": ["left_on_putio:10"], "confirm": true }),
    )
    .await;
    assert_eq!(body["done"], json!([]));
    assert_eq!(body["skipped"][0]["key"], "left_on_putio:10");
    delete.assert_async().await;
}
