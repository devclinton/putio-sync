//! The Release search check (feature 068) against a local mock of a Torznab feed

use mockito::{Matcher, Server};
use putio_sync_client::{PutioApiClient, RetryPolicy};
use putio_sync_core::cleanup::EmptyFolderCleanup;
use putio_sync_core::config::Config;
use putio_sync_doctor::{CheckId, Doctor, Status};
use std::sync::Arc;

const KEY: &str = "doctor-torznab-key-51c9";
const CAPS: &str = r#"<?xml version="1.0"?><caps><server title="Mock"/><searching><search available="yes" supportedParams="q"/></searching><categories><category id="2000" name="Movies"/></categories></caps>"#;

async fn check(config: Config) -> putio_sync_doctor::CheckResult {
    let putio = Server::new_async().await;
    let client = Arc::new(
        PutioApiClient::with_base_url("t".into(), putio.url()).with_retry_policy(RetryPolicy {
            max_attempts: 1,
            ..RetryPolicy::default()
        }),
    );
    let cleanup = Arc::new(EmptyFolderCleanup::from_config(client.clone(), &config));
    let doctor = Doctor::new(config, client, None, cleanup);
    let report = doctor.run().await;
    report.check(CheckId::ReleaseSearch).unwrap().clone()
}

fn config(url: &str) -> Config {
    let mut config = Config::default();
    config.search.url = url.to_string();
    config.search.api_key = KEY.to_string();
    config.search.timeout_secs = 2;
    config
}

fn text(result: &putio_sync_doctor::CheckResult) -> String {
    serde_json::to_string(result).unwrap()
}

#[tokio::test]
async fn skipped_with_nothing_sent_when_no_server_is_set() {
    let result = check(Config::default()).await;
    assert_eq!(result.status, Status::Skipped);
}

#[tokio::test]
async fn ok_when_the_server_answers_caps() {
    let mut server = Server::new_async().await;
    let caps = server
        .mock("GET", "/1/api")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("t".into(), "caps".into()),
            Matcher::UrlEncoded("apikey".into(), KEY.into()),
        ]))
        .with_body(CAPS)
        .create_async()
        .await;
    let result = check(config(&format!("{}/1/api", server.url()))).await;
    assert_eq!(result.status, Status::Ok, "{}", text(&result));
    assert!(!text(&result).contains(KEY));
    assert!(!text(&result).contains("/1/api"), "{}", text(&result));
    caps.assert_async().await;
}

#[tokio::test]
async fn a_refused_key_is_a_problem_that_never_quotes_the_key() {
    let mut server = Server::new_async().await;
    server
        .mock("GET", "/1/api")
        .match_query(Matcher::Any)
        .with_body(r#"<?xml version="1.0"?><error code="100" description="Invalid API Key"/>"#)
        .create_async()
        .await;
    let result = check(config(&format!("{}/1/api", server.url()))).await;
    assert_eq!(result.status, Status::Problem);
    assert!(
        text(&result).contains("refused the API key"),
        "{}",
        text(&result)
    );
    assert!(!text(&result).contains(KEY));
}

#[tokio::test]
async fn a_server_that_is_down_or_not_torznab_is_a_problem() {
    // Nothing listens on port 9 of this machine
    let down = check(config("http://127.0.0.1:9/1/api")).await;
    assert_eq!(down.status, Status::Problem, "{}", text(&down));
    assert!(!text(&down).contains(KEY));

    let mut server = Server::new_async().await;
    server
        .mock("GET", "/1/api")
        .match_query(Matcher::Any)
        .with_body("<html><body>Sign in</body></html>")
        .create_async()
        .await;
    let other = check(config(&format!("{}/1/api", server.url()))).await;
    assert_eq!(other.status, Status::Problem, "{}", text(&other));
}
