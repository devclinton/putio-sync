//! Put.io ids in the API's JSON are numbers (feature 069). Written before the id type
//! can hold a text id, and unchanged by it: a client, the web UI or a plugin that reads
//! `file_id` or a transfer's `id` as a number keeps working.

mod common;

use axum::http::StatusCode;
use common::{body_json, test_app, TestApp};
use putio_sync_db::models::{HistoryAction, QueueStatus};
use serde_json::{json, Value};

/// An id that does not fit in 32 bits, as Put.io's do
const BIG: i64 = 1_234_567_890_123;

fn transfer(id: i64, file_id: Option<i64>) -> Value {
    json!({
        "id": id, "name": "Show", "size": 1000, "status": "COMPLETED",
        "down_speed": 0, "up_speed": 0, "downloaded": 1000, "uploaded": 0,
        "percent_done": 100, "estimated_time": null, "peers_connected": 0,
        "peers_sending_to_us": 0, "availability": 100, "current_ratio": "0.00",
        "seconds_seeding": 0, "error_message": null,
        "created_at": "2026-10-25T12:00:00Z", "finished_at": "2026-10-25T13:00:00Z",
        "save_parent_id": 0, "file_id": file_id, "is_private": false,
        "magneturi": "", "source": null, "type": "TORRENT"
    })
}

fn entry(id: i64, name: &str, parent_id: i64, folder: bool) -> Value {
    json!({
        "id": id, "name": name, "size": 100,
        "file_type": if folder { "FOLDER" } else { "VIDEO" },
        "parent_id": parent_id, "is_folder": folder, "is_shared": false
    })
}

async fn mock(app: &mut TestApp, path: &str, body: Value) -> mockito::Mock {
    app.putio
        .mock("GET", path)
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(body.to_string())
        .create_async()
        .await
}

async fn get(app: &TestApp, path: &str) -> Value {
    let response = app.get(path).await;
    assert_eq!(response.status(), StatusCode::OK, "{path}");
    body_json(response).await
}

/// Every value under `key`, anywhere in `value`
fn under<'a>(value: &'a Value, key: &str, found: &mut Vec<&'a Value>) {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                if k == key {
                    found.push(v);
                }
                under(v, key, found);
            }
        }
        Value::Array(items) => items.iter().for_each(|v| under(v, key, found)),
        _ => {}
    }
}

/// `key` appears in `body`, holds `id` somewhere, and is never anything but a number or
/// null
fn number(body: &Value, key: &str, id: i64) {
    let mut found = Vec::new();
    under(body, key, &mut found);
    assert!(
        found.iter().any(|v| **v == json!(id)),
        "no {key} = {id} in {body}"
    );
    for v in found {
        assert!(v.is_i64() || v.is_null(), "{key} is {v} in {body}");
    }
}

#[tokio::test]
async fn the_queue_lists_file_ids_as_numbers() {
    let app = test_app().await;
    app.seed_queue(&[(BIG, "a.mkv", QueueStatus::Pending)])
        .await;
    let body = get(&app, "/local/queue").await;
    number(&body, "file_id", BIG);
    assert_eq!(body["items"][0]["file_id"].to_string(), BIG.to_string());
}

#[tokio::test]
async fn history_lists_file_ids_as_numbers() {
    let app = test_app().await;
    app.db()
        .history()
        .insert(BIG, "a.mkv", 1024, HistoryAction::Downloaded, None, None)
        .await
        .unwrap();
    let body = get(&app, "/history").await;
    number(&body, "file_id", BIG);
}

#[tokio::test]
async fn transfers_and_their_files_list_ids_as_numbers() {
    let mut app = test_app().await;
    let show = entry(BIG + 1, "Show", 0, true);
    let files = vec![entry(BIG + 2, "e01.mkv", BIG + 1, false)];
    let _mocks = [
        app.mock_file(BIG + 1, json!({ "file": show, "status": "OK" }))
            .await,
        app.mock_files_list(
            BIG + 1,
            json!({ "files": files, "parent": show, "status": "OK" }),
        )
        .await,
        mock(
            &mut app,
            &format!("/transfers/{BIG}"),
            json!({ "status": "OK", "transfer": transfer(BIG, Some(BIG + 1)) }),
        )
        .await,
        mock(
            &mut app,
            "/transfers/list",
            json!({ "status": "OK", "transfers": [transfer(BIG, Some(BIG + 1))] }),
        )
        .await,
    ];

    let list = get(&app, "/putio/transfers").await;
    number(&list, "id", BIG);

    let one = get(&app, &format!("/putio/transfers/{BIG}")).await;
    number(&one, "id", BIG);

    let listed = get(&app, &format!("/putio/transfers/{BIG}/files")).await;
    number(&listed, "file_id", BIG + 2);
    number(&listed, "transfer_id", BIG);
}

#[tokio::test]
async fn files_list_ids_and_parents_as_numbers() {
    let mut app = test_app().await;
    let show = entry(BIG, "Show", 0, true);
    let files = vec![entry(BIG + 2, "e01.mkv", BIG, false)];
    let _list = app
        .mock_files_list(
            BIG,
            json!({ "files": files, "parent": show, "status": "OK" }),
        )
        .await;
    let body = get(&app, &format!("/putio/files?parent_id={BIG}")).await;
    number(&body, "id", BIG + 2);
    number(&body, "parent_id", BIG);
}

/// A path parameter made of digits is a Put.io id
#[tokio::test]
async fn a_queue_row_is_addressed_by_its_number() {
    let app = test_app().await;
    app.seed_queue(&[
        (BIG, "a.mkv", QueueStatus::Pending),
        (BIG + 1, "b.mkv", QueueStatus::Pending),
    ])
    .await;
    let response = app
        .post_json(&format!("/local/queue/{BIG}/move_up"), json!({}))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = app
        .post_json("/local/queue/not-a-row/move_up", json!({}))
        .await;
    assert!(response.status().is_client_error());
}
