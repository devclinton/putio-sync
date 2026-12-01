//! Two providers in one install (feature 071, step 4): what a route may do is decided by
//! the provider that holds the id it was given, and `/status` lists every provider.

mod common;

use axum::http::{Method, StatusCode};
use common::{body_json, test_app, test_app_with_both};
use mockito::Matcher;
use serde_json::json;

#[tokio::test]
async fn a_route_is_allowed_or_refused_by_the_provider_that_holds_the_id() {
    let (mut app, _fake) = test_app_with_both(&[("a1", "film.mkv", 10)]).await;
    let retried = app
        .putio
        .mock("POST", "/transfers/retry")
        .match_body(Matcher::Json(json!({ "id": 42 })))
        .with_header("content-type", "application/json")
        .with_body(r#"{"status":"OK","transfer":{"id":42}}"#)
        .expect(1)
        .create_async()
        .await;
    app.putio
        .mock("GET", "/transfers/42")
        .with_header("content-type", "application/json")
        .with_body(
            json!({ "status": "OK", "transfer": {
                "id": 42, "name": "Ubuntu ISO", "size": 1024, "status": "IN_QUEUE",
                "down_speed": 0, "up_speed": 0, "downloaded": 0, "uploaded": 0,
                "percent_done": 0, "estimated_time": 0, "peers": 0, "availability": 0,
                "current_ratio": 0.0, "seconds_seeding": 0, "error_message": null,
                "created_at": "2026-10-25T12:00:00Z", "finished_at": null,
                "save_parent_id": 0, "file_id": null, "is_private": false
            }})
            .to_string(),
        )
        .create_async()
        .await;

    // Put.io can retry, and the id is Put.io's
    let response = app
        .req(
            Method::POST,
            "/putio/transfers/42/retry",
            Some(&app.token),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    retried.assert_async().await;

    // The other provider cannot, and Put.io is not asked on its behalf
    let response = app
        .req(
            Method::POST,
            "/putio/transfers/fake:a1/retry",
            Some(&app.token),
            None,
        )
        .await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    let body = body_json(response).await.to_string();
    assert!(body.contains("fake"), "{body}");
    retried.assert_async().await;

    // An id of a provider this install does not use is refused, not sent to the default
    let response = app
        .req(
            Method::POST,
            "/putio/transfers/rd:ONE/retry",
            Some(&app.token),
            None,
        )
        .await;
    assert!(response.status().is_client_error() || response.status().is_server_error());
    retried.assert_async().await;
}

#[tokio::test]
async fn status_lists_every_provider_with_the_default_first() {
    let (app, _fake) = test_app_with_both(&[]).await;
    let status = body_json(app.get("/status").await).await;
    assert_eq!(status["provider"]["name"], "putio", "{status}");
    let all = status["providers"].as_array().unwrap();
    let names: Vec<_> = all.iter().map(|p| p["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["putio", "fake"]);
    assert_eq!(all[0]["capabilities"]["retry_transfer"], true);
    assert_eq!(all[1]["capabilities"]["retry_transfer"], false);

    // One provider: the list holds just that one
    let app = test_app().await;
    let status = body_json(app.get("/status").await).await;
    let all = status["providers"].as_array().unwrap();
    assert_eq!(all.len(), 1, "{status}");
    assert_eq!(all[0], status["provider"]);
}
