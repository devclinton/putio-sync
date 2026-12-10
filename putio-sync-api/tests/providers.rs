//! Settings › Providers (feature 071, step 7): the list, signing in with a pasted token,
//! signing out, choosing the default provider, usage, and the `provider` field on rows.
//! Real-Debrid is a mock server; nothing here has met a real account.

mod common;

use axum::http::{Method, StatusCode};
use common::{body_json, test_app, test_app_with_both, TestApp};
use serde_json::{json, Value};

const RD_TOKEN: &str = "rd-token";

/// A Real-Debrid stand-in that knows `RD_TOKEN` and refuses any other
async fn real_debrid() -> mockito::ServerGuard {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/user")
        .match_header("authorization", format!("Bearer {RD_TOKEN}").as_str())
        .with_header("content-type", "application/json")
        .with_body(r#"{"id":7,"username":"ada","email":"a@b.c","type":"premium","premium":172800}"#)
        .create_async()
        .await;
    server
        .mock("GET", "/user")
        .match_header("authorization", "Bearer nope")
        .with_status(401)
        .with_body(r#"{"error":"bad_token","error_code":8}"#)
        .create_async()
        .await;
    server
}

/// `app` checking Real-Debrid tokens against `server`
fn checking_at(mut app: TestApp, server: &mockito::ServerGuard) -> TestApp {
    app.state = app
        .state
        .clone()
        .with_provider_base_url("real-debrid", &server.url());
    app.router = putio_sync_api::router(app.state.clone());
    app
}

fn row<'a>(body: &'a Value, name: &str) -> &'a Value {
    body["providers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {body}"))
}

async fn config_file(app: &TestApp) -> String {
    let path = app.state.config_path.as_ref().unwrap();
    std::fs::read_to_string(path.as_ref()).unwrap()
}

#[tokio::test]
async fn every_provider_is_listed_with_whether_it_is_signed_in_and_no_token() {
    let app = test_app().await;
    let body = body_json(app.get("/providers").await).await;
    let putio = row(&body, "putio");
    assert_eq!(putio["default"], true);
    assert_eq!(putio["in_use"], true);
    assert_eq!(putio["signed_in"], true);
    let rd = row(&body, "real-debrid");
    assert_eq!(rd["label"], "Real-Debrid");
    assert_eq!(
        (rd["in_use"].clone(), rd["signed_in"].clone()),
        (json!(false), json!(false))
    );
    assert_eq!(rd["capabilities"]["folders"], false);
    assert!(!body.to_string().contains(common::PUTIO_TOKEN));
}

#[tokio::test]
async fn a_pasted_token_is_checked_saved_and_needs_a_restart_for_a_new_provider() {
    let server = real_debrid().await;
    let (app, _fake) = test_app_with_both(&[]).await;
    let app = checking_at(app, &server);

    let refused = app
        .req(
            Method::PUT,
            "/providers/real-debrid/token",
            Some(&app.token),
            Some(json!({"token": "nope"})),
        )
        .await;
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
    assert!(!config_file(&app).await.contains("real-debrid"));

    let saved = app
        .req(
            Method::PUT,
            "/providers/real-debrid/token",
            Some(&app.token),
            Some(json!({"token": RD_TOKEN})),
        )
        .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let body = body_json(saved).await;
    assert_eq!(body["restart"], true, "{body}");
    assert!(
        body["message"].as_str().unwrap().contains("Restart"),
        "{body}"
    );
    assert_eq!(row(&body, "real-debrid")["signed_in"], true);
    let file = config_file(&app).await;
    assert!(file.contains("[providers.real-debrid]"), "{file}");
    assert!(file.contains(RD_TOKEN));
    assert!(!body.to_string().contains(RD_TOKEN));
    // The running config has it too
    let config = app.state.config.read().await;
    assert_eq!(
        config.providers["real-debrid"].token.as_deref(),
        Some(RD_TOKEN)
    );
}

#[tokio::test]
async fn signing_out_removes_the_token_and_the_default_cannot_be_signed_out() {
    let server = real_debrid().await;
    let (app, _fake) = test_app_with_both(&[]).await;
    let app = checking_at(app, &server);
    app.req(
        Method::PUT,
        "/providers/real-debrid/token",
        Some(&app.token),
        Some(json!({"token": RD_TOKEN})),
    )
    .await;
    {
        let mut config = app.state.config.write().await;
        config.watch.provider = Some("real-debrid".into());
    }

    let out = app
        .req(
            Method::DELETE,
            "/providers/real-debrid",
            Some(&app.token),
            None,
        )
        .await;
    assert_eq!(out.status(), StatusCode::OK);
    let body = body_json(out).await;
    assert_eq!(row(&body, "real-debrid")["signed_in"], false);
    assert!(!config_file(&app).await.contains(RD_TOKEN));
    let config = app.state.config.read().await.clone();
    assert!(!config.providers["real-debrid"].enabled);
    assert_eq!(
        config.watch.provider, None,
        "the watch folders go to the default again"
    );

    let default = app
        .req(Method::DELETE, "/providers/putio", Some(&app.token), None)
        .await;
    assert_eq!(default.status(), StatusCode::BAD_REQUEST);
    let unknown = app
        .req(Method::DELETE, "/providers/nowhere", Some(&app.token), None)
        .await;
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn the_default_provider_is_swapped_with_both_tokens_kept() {
    let server = real_debrid().await;
    let (app, _fake) = test_app_with_both(&[]).await;
    let app = checking_at(app, &server);

    let first = app
        .req(
            Method::PUT,
            "/providers",
            Some(&app.token),
            Some(json!({"default": "real-debrid"})),
        )
        .await;
    assert_eq!(first.status(), StatusCode::BAD_REQUEST, "sign in first");

    app.req(
        Method::PUT,
        "/providers/real-debrid/token",
        Some(&app.token),
        Some(json!({"token": RD_TOKEN})),
    )
    .await;
    let swapped = app
        .req(
            Method::PUT,
            "/providers",
            Some(&app.token),
            Some(json!({"default": "real-debrid"})),
        )
        .await;
    assert_eq!(swapped.status(), StatusCode::OK);
    let body = body_json(swapped).await;
    assert_eq!(body["restart"], true);
    let config = app.state.config.read().await.clone();
    assert_eq!(config.provider.name, "real-debrid");
    assert_eq!(config.auth.unwrap().token.as_deref(), Some(RD_TOKEN));
    assert_eq!(
        config.providers["putio"].token.as_deref(),
        Some(common::PUTIO_TOKEN)
    );
    assert_eq!(config.providers["real-debrid"].token, None);
    let file = config_file(&app).await;
    assert!(file.contains("name = \"real-debrid\""), "{file}");
}

#[tokio::test]
async fn usage_is_asked_of_a_provider_in_use_only() {
    let (app, _fake) = test_app_with_both(&[]).await;
    let missing = app.get("/providers/real-debrid/usage").await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    let fake = body_json(app.get("/providers/fake/usage").await).await;
    assert!(fake.get("quota").is_some(), "{fake}");
    // A provider that does not answer is a bad gateway, not this server failing
    let down = app.get("/providers/putio/usage").await;
    assert_eq!(down.status(), StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn signing_out_of_a_provider_never_signed_in_is_not_found() {
    let (app, _fake) = test_app_with_both(&[]).await;
    let out = app
        .req(
            Method::DELETE,
            "/providers/real-debrid",
            Some(&app.token),
            None,
        )
        .await;
    assert_eq!(out.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn rows_say_whose_they_are_only_with_several_providers() {
    let (mut app, _fake) = test_app_with_both(&[("a1", "film.mkv", 10)]).await;
    app.putio
        .mock("GET", "/files/list")
        .match_query(mockito::Matcher::Any)
        .with_header("content-type", "application/json")
        .with_body(
            json!({"status": "OK", "files": [], "parent": {
                "id": 0, "name": "Your Files", "size": 0, "file_type": "FOLDER",
                "parent_id": null, "created_at": "2026-01-01T00:00:00"
            }})
            .to_string(),
        )
        .create_async()
        .await;
    let files = body_json(app.get("/putio/files?parent_id=0").await).await;
    let items = files["items"].as_array().unwrap();
    let film = items
        .iter()
        .find(|f| f["name"] == "film.mkv")
        .unwrap_or_else(|| panic!("{files}"));
    assert_eq!(film["provider"], "fake");

    // One provider: no `provider` key at all
    let mut app = test_app().await;
    app.putio
        .mock("GET", "/files/list")
        .match_query(mockito::Matcher::Any)
        .with_header("content-type", "application/json")
        .with_body(
            json!({"status": "OK", "files": [{
                "id": 5, "name": "a.mkv", "size": 1, "file_type": "VIDEO",
                "parent_id": 0, "created_at": "2026-01-01T00:00:00"
            }], "parent": {
                "id": 0, "name": "Your Files", "size": 0, "file_type": "FOLDER",
                "parent_id": null, "created_at": "2026-01-01T00:00:00"
            }})
            .to_string(),
        )
        .create_async()
        .await;
    let files = body_json(app.get("/putio/files?parent_id=0").await).await;
    assert!(files["items"][0].get("provider").is_none(), "{files}");
}
