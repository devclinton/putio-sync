//! Setup with `[provider] name = "real-debrid"` (feature 069, T018): the wizard signs
//! in with a pasted API token checked against `/user`, the device link stays Put.io's,
//! and the saved config keeps the provider. Against a mock; no real account.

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
        // Nothing listens here: a call to Put.io would fail the test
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
}

#[tokio::test]
async fn a_pasted_token_is_checked_and_saved_with_the_provider() {
    let mut server = mockito::Server::new_async().await;
    let user = server
        .mock("GET", "/user")
        .match_header("authorization", format!("Bearer {TOKEN}").as_str())
        .with_body(r#"{"id":7,"username":"ada","email":"ada@example.invalid","type":"premium"}"#)
        .expect(1)
        .create_async()
        .await;
    // No torrents: an empty account
    server
        .mock("GET", "/torrents")
        .match_query(mockito::Matcher::Any)
        .with_status(204)
        .create_async()
        .await;
    let s = Setup::new(&server.url());

    let (_, session) = s.call(Method::GET, "/setup/session", None).await;
    assert_eq!(session["provider"], "real-debrid");

    assert_eq!(session["link_available"], true, "no app ID is needed");

    let (status, body) = s
        .call(
            Method::POST,
            "/setup/putio/token",
            Some(json!({ "token": format!("  {TOKEN}\n") })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    user.assert_async().await;
    assert_eq!(body["account"]["username"], "ada");
    assert!(!body.to_string().contains(TOKEN), "the token is not echoed");

    // No folders of the user's own to make rules for, and a dry run that finds nothing
    let (status, folders) = s.call(Method::GET, "/setup/putio/folders", None).await;
    assert_eq!((status, folders), (StatusCode::OK, json!([])));
    let downloads = s.dir.path().join("downloads");
    let (status, _) = s
        .call(
            Method::PUT,
            "/setup/folder",
            Some(json!({ "path": downloads, "create": true })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, report) = s.call(Method::POST, "/setup/dry-run", None).await;
    assert_eq!(status, StatusCode::OK, "{report}");

    let (status, body) = s.call(Method::POST, "/setup/finish", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, session) = s.call(Method::GET, "/setup/session", None).await;
    assert!(!session.to_string().contains(TOKEN));

    let text = std::fs::read_to_string(s.dir.path().join("config.toml")).unwrap();
    let saved: Config = toml::from_str(&text).unwrap();
    assert_eq!(saved.provider.name, "real-debrid");
    assert_eq!(saved.auth.unwrap().token.as_deref(), Some(TOKEN));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(s.dir.path().join("config.toml"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "the same file mode as a Put.io token");
    }
}

#[tokio::test]
async fn a_token_real_debrid_refuses_is_not_kept() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/user")
        .with_status(401)
        .with_body(r#"{"error":"bad_token","error_code":8}"#)
        .create_async()
        .await;
    let s = Setup::new(&server.url());
    let (status, body) = s
        .call(
            Method::POST,
            "/setup/putio/token",
            Some(json!({ "token": TOKEN })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body.to_string().contains("Real-Debrid refused the token"),
        "{body}"
    );
    assert!(!body.to_string().contains(TOKEN));
    let (status, body) = s
        .call(
            Method::POST,
            "/setup/putio/token",
            Some(json!({ "token": " " })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body.to_string().contains("Paste the Real-Debrid token"),
        "{body}"
    );
    let (status, _) = s.call(Method::POST, "/setup/finish", None).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "nothing to save without an account"
    );
}

/// Real-Debrid's device sign-in through the wizard's link routes (feature 071): a code
/// to type, "pending" until it is typed, then the account; finish saves the token and
/// what renews it.
#[tokio::test]
async fn a_code_typed_at_real_debrid_signs_in_and_what_renews_the_token_is_saved() {
    let mut server = mockito::Server::new_async().await;
    server
        .mock("GET", "/oauth/v2/device/code")
        .match_query(mockito::Matcher::Any)
        .with_body(r#"{"device_code":"DEVICE-secret","user_code":"ABCD1234","interval":5,"expires_in":600,"verification_url":"https://real-debrid.com/device"}"#)
        .create_async()
        .await;
    let waiting = server
        .mock("GET", "/oauth/v2/device/credentials")
        .match_query(mockito::Matcher::Any)
        .with_status(403)
        .create_async()
        .await;
    server
        .mock("GET", "/user")
        .match_header("authorization", "Bearer ACCESS-secret")
        .with_body(r#"{"id":7,"username":"ada","email":"ada@example.invalid","type":"premium"}"#)
        .create_async()
        .await;
    server
        .mock("GET", "/torrents")
        .match_query(mockito::Matcher::Any)
        .with_status(204)
        .create_async()
        .await;
    let s = Setup::new(&server.url());

    let (status, body) = s.call(Method::POST, "/setup/putio/link", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["code"], "ABCD1234");
    assert_eq!(body["link_url"], "https://real-debrid.com/device");
    assert!(!body.to_string().contains("DEVICE-secret"));

    let (_, body) = s.call(Method::GET, "/setup/putio/link", None).await;
    assert_eq!(body["state"], "pending");
    waiting.remove_async().await;

    server
        .mock("GET", "/oauth/v2/device/credentials")
        .match_query(mockito::Matcher::UrlEncoded(
            "code".into(),
            "DEVICE-secret".into(),
        ))
        .with_body(r#"{"client_id":"made-id","client_secret":"made-secret"}"#)
        .create_async()
        .await;
    server
        .mock("POST", "/oauth/v2/token")
        .with_body(r#"{"access_token":"ACCESS-secret","expires_in":3600,"token_type":"Bearer","refresh_token":"REFRESH-secret"}"#)
        .create_async()
        .await;
    let (status, body) = s.call(Method::GET, "/setup/putio/link", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["state"], "linked");
    assert_eq!(body["account"]["username"], "ada");
    for secret in ["ACCESS-secret", "REFRESH-secret", "made-secret"] {
        assert!(!body.to_string().contains(secret), "{secret} is not echoed");
    }

    let downloads = s.dir.path().join("downloads");
    let (status, _) = s
        .call(
            Method::PUT,
            "/setup/folder",
            Some(json!({ "path": downloads, "create": true })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = s.call(Method::POST, "/setup/finish", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let saved = Config::load(s.dir.path().join("config.toml")).unwrap();
    saved.validate().unwrap();
    assert_eq!(saved.provider.name, "real-debrid");
    assert_eq!(saved.auth.unwrap().token.as_deref(), Some("ACCESS-secret"));
    let section = &saved.providers["real-debrid"];
    assert_eq!(section.token, None);
    assert_eq!(section.client_id.as_deref(), Some("made-id"));
    assert_eq!(section.client_secret.as_deref(), Some("made-secret"));
    assert_eq!(section.refresh_token.as_deref(), Some("REFRESH-secret"));
    assert!(section.token_expires_at.unwrap() > 0);
}
