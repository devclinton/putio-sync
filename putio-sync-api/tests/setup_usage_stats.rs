//! Setup asks about usage and error reports (feature 072, task 7): the wizard's Review step
//! shows the exact payload and saves the answer with the rest of the config.

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use putio_sync_api::{setup_router, SetupState};
use putio_sync_core::config::Config;
use putio_sync_core::setup::SetupReason;
use serde_json::{json, Value};
use tower::ServiceExt;

const TOKEN: &str = "SECRET-rd-token-0123456789";

struct Setup {
    state: SetupState,
    dir: tempfile::TempDir,
}

impl Setup {
    fn new(real_debrid: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let base: Config = toml::from_str("[provider]\nname = \"real-debrid\"\n").unwrap();
        let state = SetupState::new(
            dir.path().join("config.toml"),
            Some(base),
            vec![SetupReason::NoCredentials],
        )
        .with_real_debrid_base_url(real_debrid)
        .with_putio_base_url("http://127.0.0.1:1");
        Self { state, dir }
    }

    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let req = Request::builder().method(method).uri(path).header(
            header::AUTHORIZATION,
            format!("Bearer {}", self.state.code()),
        );
        let req = match body {
            Some(body) => req
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let res = setup_router(self.state.clone()).oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    /// Connect an account and pick a folder so `finish` can run
    async fn ready(&self, server: &mut mockito::ServerGuard) {
        server
            .mock("GET", "/user")
            .with_body(r#"{"id":7,"username":"ada","email":"a@example.invalid","type":"premium"}"#)
            .create_async()
            .await;
        let (status, body) = self
            .call(
                Method::POST,
                "/setup/putio/token",
                Some(json!({ "token": TOKEN })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let downloads = self.dir.path().join("downloads");
        let (status, _) = self
            .call(
                Method::PUT,
                "/setup/folder",
                Some(json!({ "path": downloads, "create": true })),
            )
            .await;
        assert_eq!(status, StatusCode::OK);
    }

    fn saved(&self) -> Config {
        let text = std::fs::read_to_string(self.dir.path().join("config.toml")).unwrap();
        toml::from_str(&text).unwrap()
    }
}

#[tokio::test]
async fn the_payload_preview_has_a_schema_and_makes_no_files() {
    let s = Setup::new("http://127.0.0.1:1");
    let (status, body) = s.call(Method::GET, "/setup/usage-stats", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["payload"]["schema"].is_number(), "{body}");
    assert!(body["payload"]["install_id"].is_string(), "{body}");
    assert!(
        !s.dir.path().join("usage-stats.json").exists(),
        "looking does not save an install id"
    );
}

#[tokio::test]
async fn no_is_saved_to_the_config_file() {
    let mut server = mockito::Server::new_async().await;
    let s = Setup::new(&server.url());
    s.ready(&mut server).await;
    let (status, _) = s
        .call(
            Method::PUT,
            "/setup/usage-stats",
            Some(json!({ "enabled": false })),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, body) = s.call(Method::POST, "/setup/finish", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(s.saved().usage_stats.enabled, Some(false));
}

#[tokio::test]
async fn yes_is_saved_and_an_unanswered_setup_saves_nothing() {
    let mut server = mockito::Server::new_async().await;
    let s = Setup::new(&server.url());
    s.ready(&mut server).await;
    s.call(
        Method::PUT,
        "/setup/usage-stats",
        Some(json!({ "enabled": true })),
    )
    .await;
    let (status, body) = s.call(Method::POST, "/setup/finish", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(s.saved().usage_stats.enabled, Some(true));

    let mut server = mockito::Server::new_async().await;
    let s = Setup::new(&server.url());
    s.ready(&mut server).await;
    let (status, body) = s.call(Method::POST, "/setup/finish", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(s.saved().usage_stats.enabled, None, "no answer, no entry");
}
