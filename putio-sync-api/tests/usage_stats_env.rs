//! `PUTIO_SYNC_USAGE_STATS` decides the answer (feature 072, final review I4): both GETs tell
//! the UI, so it can lock its checkbox. Its own test binary, because it sets the process
//! environment and the other tests assume it is unset.

mod common;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use common::{body_json, test_app};
use putio_sync_api::{setup_router, SetupState};
use putio_sync_core::config::Config;
use putio_sync_core::setup::SetupReason;
use serde_json::Value;
use tower::ServiceExt;

async fn setup_get() -> Value {
    let dir = tempfile::tempdir().unwrap();
    let base: Config = toml::from_str("[provider]\nname = \"real-debrid\"\n").unwrap();
    let state = SetupState::new(
        dir.path().join("config.toml"),
        Some(base),
        vec![SetupReason::NoCredentials],
    );
    let req = Request::builder()
        .method(Method::GET)
        .uri("/setup/usage-stats")
        .header(header::AUTHORIZATION, format!("Bearer {}", state.code()))
        .body(Body::empty())
        .unwrap();
    let res = setup_router(state).oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    body_json(res).await
}

#[tokio::test]
async fn both_views_report_the_env_override() {
    let app = test_app().await;

    std::env::remove_var("PUTIO_SYNC_USAGE_STATS");
    let v = body_json(app.get("/usage-stats").await).await;
    assert_eq!(v["env_override"], false);
    assert_eq!(setup_get().await["env_override"], false);

    std::env::set_var("PUTIO_SYNC_USAGE_STATS", "0");
    let v = body_json(app.get("/usage-stats").await).await;
    assert_eq!(v["env_override"], true);
    assert_eq!(v["enabled"], false);
    let s = setup_get().await;
    assert_eq!(
        (s["env_override"].clone(), s["enabled"].clone()),
        (true.into(), false.into())
    );

    std::env::set_var("PUTIO_SYNC_USAGE_STATS", "1");
    assert_eq!(
        body_json(app.get("/usage-stats").await).await["enabled"],
        true
    );
    assert_eq!(setup_get().await["enabled"], true);

    // An unknown value is ignored, so nothing is locked
    std::env::set_var("PUTIO_SYNC_USAGE_STATS", "maybe");
    assert_eq!(
        body_json(app.get("/usage-stats").await).await["env_override"],
        false
    );
    std::env::remove_var("PUTIO_SYNC_USAGE_STATS");
}
