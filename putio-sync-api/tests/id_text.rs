//! A text id (`rd:…`, feature 069) in the API: a string in JSON, accepted in a path, and
//! refused with a plain message where the route is Put.io's own. Put.io ids are pinned
//! as numbers in `id_json.rs`.

mod common;

use axum::http::StatusCode;
use common::{body_json, test_app};
use putio_sync_client::RemoteId;
use putio_sync_db::models::QueueStatus;
use serde_json::json;

const TEXT: &str = "rd:ABC123";

/// A higher priority is listed first
async fn seed(app: &common::TestApp, id: RemoteId, name: &str, priority: i64) {
    app.db()
        .queue()
        .add(
            id,
            name,
            1024,
            "http://unused",
            "",
            priority,
            QueueStatus::Pending,
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn the_queue_lists_a_text_id_as_a_string_beside_a_number() {
    let app = test_app().await;
    seed(&app, 7.into(), "a.mkv", 1).await;
    seed(&app, TEXT.parse().unwrap(), "b.mkv", 0).await;
    let response = app.get("/local/queue").await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["items"][0]["file_id"], json!(7));
    assert_eq!(body["items"][1]["file_id"], json!(TEXT));
}

#[tokio::test]
async fn a_queue_row_is_addressed_by_a_text_id() {
    let app = test_app().await;
    seed(&app, 7.into(), "a.mkv", 1).await;
    seed(&app, TEXT.parse().unwrap(), "b.mkv", 0).await;
    let response = app
        .post_json(&format!("/local/queue/{TEXT}/move_up"), json!({}))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(app.get("/local/queue").await).await;
    assert_eq!(body["items"][0]["file_id"], json!(TEXT));
    assert_eq!(body["items"][1]["file_id"], json!(7));
}

#[tokio::test]
async fn a_route_that_is_only_putio_refuses_a_text_id() {
    let app = test_app().await;
    let response = app
        .post_json(&format!("/putio/transfers/{TEXT}/retry"), json!({}))
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body = body_json(response).await;
    assert_eq!(body["error"], json!(format!("{TEXT} is not a Put.io id")));
}
