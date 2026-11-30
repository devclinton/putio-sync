//! Release search through Prowlarr or Jackett (feature 068): the routes are off until a
//! server is set, need a token, validate what they are given, keep links and the key to
//! themselves, and add a result as a magnet or as the .torrent the search server serves.
//! The search server here is a local mock with synthetic feeds; Put.io is a mock too.

mod common;

use axum::http::{Method, StatusCode};
use common::{body_json, body_text, test_app, test_app_with, test_app_with_fake, TestApp};
use mockito::Matcher;
use putio_sync_core::search::SearchConfig;
use serde_json::{json, Value};
use std::io::Write;
use std::sync::{Arc, Mutex, OnceLock};

const KEY: &str = "torznab-key-5f2c9a";
const HASH_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const HASH_C: &str = "cccccccccccccccccccccccccccccccccccccccc";
/// 2 GB of video: the release check passes it
const GOOD: &[u8] = b"d4:infod6:lengthi2147483648e4:name9:Movie.mkv12:piece lengthi1e6:pieces20:aaaaaaaaaaaaaaaaaaaaee";
/// 2 GB of program: the release check rejects it
const JUNK: &[u8] = b"d4:infod6:lengthi2147483648e4:name9:Movie.exe12:piece lengthi1e6:pieces20:aaaaaaaaaaaaaaaaaaaaee";

/// Every log line the tests in this file produce, from any thread
fn captured_logs() -> Arc<Mutex<Vec<u8>>> {
    static LOGS: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();
    LOGS.get_or_init(|| {
        let logs = Arc::new(Mutex::new(Vec::new()));
        let sink = logs.clone();
        let _ = tracing_subscriber::fmt()
            .with_env_filter("trace,mockito=off")
            .with_ansi(false)
            .with_writer(move || LogWriter(sink.clone()))
            .try_init();
        logs
    })
    .clone()
}

struct LogWriter(Arc<Mutex<Vec<u8>>>);

impl Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn item(title: &str, extra: &str) -> String {
    format!(
        "<item><title>{title}</title><size>2147483648</size>\
         <pubDate>Sat, 21 Nov 2026 10:15:00 +0000</pubDate>\
         <prowlarrindexer id=\"1\">Example Indexer</prowlarrindexer>\
         <torznab:attr name=\"seeders\" value=\"12\"/><torznab:attr name=\"peers\" value=\"15\"/>\
         {extra}</item>"
    )
}

fn feed(items: &[String]) -> String {
    format!(
        "<?xml version=\"1.0\"?><rss xmlns:torznab=\"http://torznab.com/schemas/2015/feed\">\
         <channel><title>Example</title>{}</channel></rss>",
        items.concat()
    )
}

/// A link on the search server, written as Prowlarr does: the key is in it
fn link(base: &str, name: &str) -> String {
    format!("<link>{base}/1/download?apikey={KEY}&amp;link={name}</link>")
}

fn magnet_attr(hash: &str) -> String {
    format!("<torznab:attr name=\"magneturl\" value=\"magnet:?xt=urn:btih:{hash}&amp;dn=Movie\"/>")
}

/// An app whose `[search]` points at `server`; no public cache is ever asked
async fn app_for(server: &mockito::ServerGuard) -> TestApp {
    app_at(server, "/1/api").await
}

/// The same, with the feed at `path` of `server`
async fn app_at(server: &mockito::ServerGuard, path: &str) -> TestApp {
    let url = format!("{}{path}", server.url());
    test_app_with(move |config| {
        config.search = SearchConfig {
            url,
            api_key: KEY.to_string(),
            timeout_secs: 5,
            ..Default::default()
        };
        config.precheck.magnet_lookup = false;
    })
    .await
}

/// Serve `body` for every search of `server`, and say nothing of Put.io's token there
async fn serve_feed(server: &mut mockito::ServerGuard, body: String) -> mockito::Mock {
    serve_feed_at(server, "/1/api", body).await
}

async fn serve_feed_at(
    server: &mut mockito::ServerGuard,
    path: &str,
    body: String,
) -> mockito::Mock {
    server
        .mock("GET", path)
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("t".into(), "search".into()),
            Matcher::UrlEncoded("apikey".into(), KEY.into()),
        ]))
        .match_header("authorization", Matcher::Missing)
        .with_body(body)
        .create_async()
        .await
}

async fn search(app: &TestApp, q: &str) -> Value {
    let response = app.get(&format!("/search?q={q}")).await;
    assert_eq!(response.status(), StatusCode::OK);
    body_json(response).await
}

async fn mock_putio_add(app: &mut TestApp, body: Matcher, times: usize) -> mockito::Mock {
    let transfer = json!({"id": 900, "name": "Movie", "size": 1000, "status": "IN_QUEUE",
        "created_at": "2026-11-26T08:00:00", "save_parent_id": 0, "is_private": false});
    app.putio
        .mock("POST", "/transfers/add")
        .match_body(body)
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(json!({"transfer": transfer, "status": "OK"}).to_string())
        .expect(times)
        .create_async()
        .await
}

async fn mock_putio_upload(app: &mut TestApp, times: usize) -> mockito::Mock {
    app.putio
        .mock("POST", "/files/upload")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(
            json!({"transfer": {"id": 5, "name": "Movie.mkv", "status": "IN_QUEUE",
                "created_at": "2026-11-26T08:00:00", "save_parent_id": 0, "is_private": false},
                "status": "OK"})
            .to_string(),
        )
        .expect(times)
        .create_async()
        .await
}

// ---------------------------------------------------------------- off until set

#[tokio::test]
async fn with_no_server_set_only_the_status_answers() {
    let app = test_app().await;
    let status = body_json(app.get("/search/status").await).await;
    assert_eq!(status, json!({ "enabled": false }));
    for (method, path, body) in [
        (Method::GET, "/search?q=anything", None),
        (Method::POST, "/search/check", Some(json!({ "id": "x.0" }))),
        (Method::POST, "/search/add", Some(json!({ "id": "x.0" }))),
    ] {
        let response = app.req(method.clone(), path, Some(&app.token), body).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{method} {path}");
        let text = body_text(response).await;
        assert!(text.contains("Release search is not set up"), "{text}");
    }
    let settings = body_json(app.get("/settings/search").await).await;
    assert_eq!(settings["enabled"], false);
    assert_eq!(settings["url"], "");
    assert_eq!(settings["api_key"], "");
}

#[tokio::test]
async fn every_route_needs_the_token() {
    let server = mockito::Server::new_async().await;
    let app = app_for(&server).await;
    for (method, path, body) in [
        (Method::GET, "/search/status", None),
        (Method::GET, "/search?q=x", None),
        (Method::POST, "/search/check", Some(json!({ "id": "x.0" }))),
        (Method::POST, "/search/add", Some(json!({ "id": "x.0" }))),
        (Method::GET, "/settings/search", None),
        (Method::PUT, "/settings/search", Some(json!({}))),
        (Method::POST, "/settings/search/preview", Some(json!({}))),
        (Method::POST, "/settings/search/test", None),
    ] {
        let response = app.req(method.clone(), path, None, body.clone()).await;
        assert_eq!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "{method} {path}"
        );
        assert!(!body_text(response).await.contains(KEY));
    }
    let response = app
        .req(Method::GET, "/search?q=x", Some("wrong-token"), None)
        .await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

// ---------------------------------------------------------------- searching

#[tokio::test]
async fn a_search_lists_results_without_links_magnets_or_the_key() {
    let logs = captured_logs();
    let mut server = mockito::Server::new_async().await;
    let base = server.url();
    let _feed = serve_feed(
        &mut server,
        feed(&[
            item("Linked.Release.1080p", &link(&base, "one")),
            item("Magnet.Release.2160p", &magnet_attr(HASH_A)),
            item(
                "Hash.Release.720p",
                &format!("<torznab:attr name=\"infohash\" value=\"{HASH_C}\"/>"),
            ),
            item(
                "Elsewhere.Release",
                "<link>https://elsewhere.example/x.torrent</link>",
            ),
            item("Nothing.To.Add", ""),
        ]),
    )
    .await;
    let app = app_for(&server).await;

    let status = body_json(app.get("/search/status").await).await;
    assert_eq!(status["enabled"], true);
    assert_eq!(status["label"], "Prowlarr");
    assert!(!status.to_string().contains("/1/api"), "{status}");

    let response = app.get("/search?q=release&cat=2000,5000").await;
    assert_eq!(response.status(), StatusCode::OK);
    let text = body_text(response).await;
    for secret in [
        KEY,
        "apikey",
        "magnet:",
        "/1/download",
        "elsewhere.example",
        HASH_A,
    ] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
    let body: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(body["count"], 5);
    let results = body["results"].as_array().unwrap();
    let vias: Vec<&str> = results.iter().map(|r| r["via"].as_str().unwrap()).collect();
    assert_eq!(vias, ["link", "magnet", "hash", "other_host", "none"]);
    let addable: Vec<bool> = results
        .iter()
        .map(|r| r["addable"].as_bool().unwrap())
        .collect();
    assert_eq!(addable, [true, true, true, false, false]);
    let first = &results[0];
    assert_eq!(first["title"], "Linked.Release.1080p");
    assert_eq!(first["size"], 2_147_483_648u64);
    assert_eq!(
        (first["seeders"].as_u64(), first["leechers"].as_u64()),
        (Some(12), Some(3))
    );
    assert_eq!(first["indexer"], "Example Indexer");
    assert_eq!(first["published"], 1_795_256_100);

    // A result that cannot be added is refused by name, with no request made for it
    for (index, said) in [(3, "not on the search server"), (4, "no magnet link")] {
        let id = results[index]["id"].as_str().unwrap();
        let response = app.post_json("/search/add", json!({ "id": id })).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let text = body_text(response).await;
        assert!(text.contains(said), "{text}");
        assert!(!text.contains("elsewhere.example"), "{text}");
    }

    let logged = String::from_utf8_lossy(&logs.lock().unwrap()).to_string();
    assert!(logged.contains("Release search"), "the search is logged");
    assert!(!logged.contains(KEY), "the key was logged");
    assert!(!logged.contains("apikey=torznab"), "the key was logged");
}

#[tokio::test]
async fn what_is_asked_is_checked_first() {
    let mut server = mockito::Server::new_async().await;
    let asked = server
        .mock("GET", Matcher::Any)
        .expect(0)
        .create_async()
        .await;
    let app = app_for(&server).await;
    let long = "x".repeat(201);
    for path in [
        "/search".to_string(),
        "/search?q=".to_string(),
        "/search?q=%20%20".to_string(),
        format!("/search?q={long}"),
        "/search?q=x&cat=tv".to_string(),
        format!("/search?q=x&cat={}", vec!["1"; 21].join(",")),
    ] {
        let response = app.get(&path).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{path}");
    }
    for (body, want) in [
        (json!({}), StatusCode::BAD_REQUEST),
        (json!({ "id": 7 }), StatusCode::BAD_REQUEST),
        (json!({ "id": "nonsense" }), StatusCode::BAD_REQUEST),
        (json!({ "id": "../../x.0" }), StatusCode::BAD_REQUEST),
        (
            json!({ "id": format!("{}.0", "0".repeat(32)) }),
            StatusCode::NOT_FOUND,
        ),
    ] {
        for path in ["/search/check", "/search/add"] {
            let response = app.post_json(path, body.clone()).await;
            let status = response.status();
            // A body that is not the shape asked for is refused by the JSON reader
            assert!(
                status == want || (want == StatusCode::BAD_REQUEST && status.is_client_error()),
                "{path} {body}: {status}"
            );
        }
    }
    asked.assert_async().await;
}

#[tokio::test]
async fn a_failing_server_is_a_502_in_our_own_words() {
    let mut server = mockito::Server::new_async().await;
    let _feed = server
        .mock("GET", "/1/api")
        .match_query(Matcher::Any)
        .with_status(500)
        .with_body(format!("trace: apikey={KEY} at /1/api"))
        .create_async()
        .await;
    let app = app_for(&server).await;
    let response = app.get("/search?q=x").await;
    assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
    let text = body_text(response).await;
    assert!(text.contains("answered HTTP 500"), "{text}");
    assert!(!text.contains(KEY) && !text.contains("trace"), "{text}");
}

#[tokio::test]
async fn searches_are_rate_limited_per_server() {
    let mut server = mockito::Server::new_async().await;
    // The count is kept for the whole program by feed address, and mockito hands a
    // server that one test is done with to the next, so this feed has a path of its own
    let _feed = serve_feed_at(&mut server, "/limited/api", feed(&[])).await;
    let app = app_at(&server, "/limited/api").await;
    for _ in 0..20 {
        assert_eq!(app.get("/search?q=x").await.status(), StatusCode::OK);
    }
    let response = app.get("/search?q=x").await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(response.headers().contains_key("retry-after"));
}

// ---------------------------------------------------------------- adding

#[tokio::test]
async fn a_magnet_result_is_added_as_its_magnet() {
    let mut server = mockito::Server::new_async().await;
    let _feed = serve_feed(
        &mut server,
        feed(&[item("Magnet.Release", &magnet_attr(HASH_A))]),
    )
    .await;
    let mut app = app_for(&server).await;
    let added = mock_putio_add(
        &mut app,
        Matcher::PartialJson(json!({ "url": format!("magnet:?xt=urn:btih:{HASH_A}&dn=Movie") })),
        1,
    )
    .await;
    let found = search(&app, "magnet").await;
    let id = found["results"][0]["id"].as_str().unwrap();

    // No cache is asked, so the check cannot say: unknown, and the add goes ahead
    let check = body_json(app.post_json("/search/check", json!({ "id": id })).await).await;
    assert_eq!(check["verdict"], "unknown");

    let response = app.post_json("/search/add", json!({ "id": id })).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["via"], "magnet");
    assert_eq!(body["transfer"]["id"], 900);
    added.assert_async().await;
}

#[tokio::test]
async fn a_hash_result_is_added_as_a_built_magnet_into_the_chosen_folder() {
    let mut server = mockito::Server::new_async().await;
    let _feed = serve_feed(
        &mut server,
        feed(&[item(
            "Hash.Release",
            &format!("<torznab:attr name=\"infohash\" value=\"{HASH_C}\"/>"),
        )]),
    )
    .await;
    let mut app = app_for(&server).await;
    let _folder = app
        .mock_file(
            77,
            json!({"file": {"id": 77, "name": "Movies", "size": 0, "file_type": "FOLDER", "parent_id": 0}, "status": "OK"}),
        )
        .await;
    let added = mock_putio_add(
        &mut app,
        Matcher::AllOf(vec![
            Matcher::Regex(format!("magnet:\\?xt=urn:btih:{HASH_C}&dn=Hash.Release")),
            Matcher::PartialJson(json!({ "save_parent_id": 77 })),
        ]),
        1,
    )
    .await;
    let found = search(&app, "hash").await;
    let id = found["results"][0]["id"].as_str().unwrap();
    let response = app
        .post_json("/search/add", json!({ "id": id, "parent_id": 77 }))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["via"], "hash");
    added.assert_async().await;
}

#[tokio::test]
async fn a_link_result_is_fetched_from_the_server_and_uploaded() {
    let logs = captured_logs();
    let mut server = mockito::Server::new_async().await;
    let base = server.url();
    let _feed = serve_feed(
        &mut server,
        feed(&[item("Linked.Release", &link(&base, "one"))]),
    )
    .await;
    let fetched = server
        .mock("GET", "/1/download")
        .match_query(Matcher::UrlEncoded("link".into(), "one".into()))
        // Put.io's token never goes to the search server
        .match_header("authorization", Matcher::Missing)
        .with_body(GOOD)
        .expect(2)
        .create_async()
        .await;
    let mut app = app_for(&server).await;
    let uploaded = mock_putio_upload(&mut app, 1).await;
    // The link, which holds the key, is never handed to Put.io
    let by_link = mock_putio_add(&mut app, Matcher::Any, 0).await;

    let found = search(&app, "linked").await;
    let id = found["results"][0]["id"].as_str().unwrap();
    let check = body_json(app.post_json("/search/check", json!({ "id": id })).await).await;
    assert_eq!(check["verdict"], "passed", "{check}");

    let response = app.post_json("/search/add", json!({ "id": id })).await;
    assert_eq!(response.status(), StatusCode::OK);
    let text = body_text(response).await;
    assert!(!text.contains(KEY), "{text}");
    let body: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(body["via"], "link");
    assert_eq!(body["check"]["verdict"], "passed");
    fetched.assert_async().await;
    uploaded.assert_async().await;
    by_link.assert_async().await;

    let logged = String::from_utf8_lossy(&logs.lock().unwrap()).to_string();
    assert!(logged.contains("Search result added"));
    assert!(!logged.contains(KEY), "the key was logged");
}

#[tokio::test]
async fn a_link_that_redirects_to_a_magnet_is_added_as_the_magnet() {
    let mut server = mockito::Server::new_async().await;
    let base = server.url();
    let _feed = serve_feed(
        &mut server,
        feed(&[item("Linked.Release", &link(&base, "two"))]),
    )
    .await;
    let _hop = server
        .mock("GET", "/1/download")
        .match_query(Matcher::Any)
        .with_status(301)
        .with_header(
            "location",
            &format!("magnet:?xt=urn:btih:{HASH_A}&dn=Movie"),
        )
        .create_async()
        .await;
    let mut app = app_for(&server).await;
    let added = mock_putio_add(
        &mut app,
        Matcher::PartialJson(json!({ "url": format!("magnet:?xt=urn:btih:{HASH_A}&dn=Movie") })),
        1,
    )
    .await;
    let uploaded = mock_putio_upload(&mut app, 0).await;
    let found = search(&app, "linked").await;
    let id = found["results"][0]["id"].as_str().unwrap();
    let response = app.post_json("/search/add", json!({ "id": id })).await;
    assert_eq!(response.status(), StatusCode::OK);
    added.assert_async().await;
    uploaded.assert_async().await;
}

#[tokio::test]
async fn a_download_sent_to_another_host_or_too_large_is_refused_and_nothing_is_added() {
    let mut other = mockito::Server::new_async().await;
    let elsewhere = other
        .mock("GET", Matcher::Any)
        .with_body(GOOD)
        .expect(0)
        .create_async()
        .await;
    let mut server = mockito::Server::new_async().await;
    let base = server.url();
    let _feed = serve_feed(
        &mut server,
        feed(&[
            item("Redirected.Release", &link(&base, "away")),
            item("Huge.Release", &link(&base, "huge")),
            item("Not.A.Torrent", &link(&base, "html")),
        ]),
    )
    .await;
    let _away = server
        .mock("GET", "/1/download")
        .match_query(Matcher::UrlEncoded("link".into(), "away".into()))
        .with_status(302)
        .with_header("location", &format!("{}/steal?apikey={KEY}", other.url()))
        .create_async()
        .await;
    let _huge = server
        .mock("GET", "/1/download")
        .match_query(Matcher::UrlEncoded("link".into(), "huge".into()))
        .with_body(vec![b'x'; 10 * 1024 * 1024 + 1])
        .create_async()
        .await;
    let _html = server
        .mock("GET", "/1/download")
        .match_query(Matcher::UrlEncoded("link".into(), "html".into()))
        .with_body("<html>Sign in</html>")
        .create_async()
        .await;
    let mut app = app_for(&server).await;
    let added = mock_putio_add(&mut app, Matcher::Any, 0).await;
    let uploaded = mock_putio_upload(&mut app, 0).await;
    let found = search(&app, "release").await;
    for (index, said) in [
        (0, "redirected the download to another address"),
        (1, "larger than a .torrent file may be"),
        (2, "not a .torrent file or a magnet link"),
    ] {
        let id = found["results"][index]["id"].as_str().unwrap();
        for path in ["/search/check", "/search/add"] {
            let response = app.post_json(path, json!({ "id": id })).await;
            assert_eq!(response.status(), StatusCode::BAD_GATEWAY, "{path} {index}");
            let text = body_text(response).await;
            assert!(text.contains(said), "{text}");
            assert!(!text.contains(KEY) && !text.contains("127.0.0.1"), "{text}");
        }
    }
    elsewhere.assert_async().await;
    added.assert_async().await;
    uploaded.assert_async().await;
}

#[tokio::test]
async fn a_rejected_release_is_not_added_unless_forced() {
    let mut server = mockito::Server::new_async().await;
    let base = server.url();
    let _feed = serve_feed(
        &mut server,
        feed(&[item("Junk.Release", &link(&base, "junk"))]),
    )
    .await;
    let _file = server
        .mock("GET", "/1/download")
        .match_query(Matcher::Any)
        .with_body(JUNK)
        .create_async()
        .await;
    let mut app = app_for(&server).await;
    let uploaded = mock_putio_upload(&mut app, 1).await;
    let found = search(&app, "junk").await;
    let id = found["results"][0]["id"].as_str().unwrap();

    let check = body_json(app.post_json("/search/check", json!({ "id": id })).await).await;
    assert_eq!(check["verdict"], "rejected", "{check}");
    assert!(check["reason"].as_str().is_some_and(|r| !r.is_empty()));
    assert!(check["reason_key"].is_string());
    assert_eq!(check["dry_run"], false);

    let response = app.post_json("/search/add", json!({ "id": id })).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert!(body_text(response).await.contains("release check rejected"));

    let response = app
        .post_json("/search/add", json!({ "id": id, "force": true }))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["check"]["verdict"], "rejected");
    uploaded.assert_async().await;
}

#[tokio::test]
async fn under_dry_run_a_rejection_is_shown_but_does_not_block() {
    let mut server = mockito::Server::new_async().await;
    let base = server.url();
    let _feed = serve_feed(
        &mut server,
        feed(&[item("Junk.Release", &link(&base, "junk"))]),
    )
    .await;
    let _file = server
        .mock("GET", "/1/download")
        .match_query(Matcher::Any)
        .with_body(JUNK)
        .create_async()
        .await;
    let url = format!("{}/1/api", server.url());
    let mut app = test_app_with(move |config| {
        config.search.url = url;
        config.search.api_key = KEY.to_string();
        config.precheck.magnet_lookup = false;
        config.precheck.dry_run = true;
    })
    .await;
    let uploaded = mock_putio_upload(&mut app, 1).await;
    let found = search(&app, "junk").await;
    let id = found["results"][0]["id"].as_str().unwrap();
    let response = app.post_json("/search/add", json!({ "id": id })).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["check"]["verdict"], "rejected");
    assert_eq!(body["check"]["dry_run"], true);
    uploaded.assert_async().await;
}

#[tokio::test]
async fn results_of_another_server_are_not_added_after_the_setting_changes() {
    let mut server = mockito::Server::new_async().await;
    let _feed = serve_feed(
        &mut server,
        feed(&[item("Magnet.Release", &magnet_attr(HASH_A))]),
    )
    .await;
    let mut app = app_for(&server).await;
    let added = mock_putio_add(&mut app, Matcher::Any, 0).await;
    let found = search(&app, "magnet").await;
    let id = found["results"][0]["id"].as_str().unwrap();
    app.state.config.write().await.search.url = "http://other.lan:9696/1/api".to_string();
    let response = app.post_json("/search/add", json!({ "id": id })).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(body_text(response).await.contains("Search again"));
    added.assert_async().await;
}

// ---------------------------------------------------------------- a provider without the features

#[tokio::test]
async fn a_provider_that_takes_no_files_or_folders_says_so() {
    let mut server = mockito::Server::new_async().await;
    let base = server.url();
    let _feed = serve_feed(
        &mut server,
        feed(&[item("Linked.Release", &link(&base, "one"))]),
    )
    .await;
    let fetched = server
        .mock("GET", "/1/download")
        .match_query(Matcher::Any)
        .with_body(GOOD)
        .expect(1)
        .create_async()
        .await;
    let (app, _fake) = test_app_with_fake(&[]).await;
    {
        let mut config = app.state.config.write().await;
        config.search.url = format!("{}/1/api", server.url());
        config.search.api_key = KEY.to_string();
        config.precheck.magnet_lookup = false;
    }
    let found = search(&app, "linked").await;
    let id = found["results"][0]["id"].as_str().unwrap();

    // A folder is refused before the search server is asked for anything
    for path in ["/search/check", "/search/add"] {
        let response = app
            .post_json(path, json!({ "id": id, "parent_id": 7 }))
            .await;
        assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED, "{path}");
        let text = body_text(response).await;
        assert!(text.contains("aving into a chosen folder"), "{text}");
    }
    // A .torrent file is one this provider cannot take
    let response = app.post_json("/search/add", json!({ "id": id })).await;
    assert_eq!(response.status(), StatusCode::NOT_IMPLEMENTED);
    let text = body_text(response).await;
    assert!(text.to_lowercase().contains("uploading"), "{text}");
    assert!(
        text.contains("is not available with this provider"),
        "{text}"
    );
    fetched.assert_async().await;
}

// ---------------------------------------------------------------- settings

#[tokio::test]
async fn the_settings_keep_the_key_to_themselves() {
    let logs = captured_logs();
    let app = test_app().await;
    let url = "http://prowlarr.lan:9696/1/api";
    let response = app
        .req(
            Method::PUT,
            "/settings/search",
            Some(&app.token),
            Some(json!({ "kind": "prowlarr", "url": url, "api_key": KEY })),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let text = body_text(response).await;
    assert!(!text.contains(KEY), "{text}");
    let saved: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(saved["api_key"], "********");
    assert_eq!(saved["enabled"], true);
    assert!(
        saved["message"].as_str().unwrap().contains("Applies now"),
        "{saved}"
    );

    // It is on at once, with no restart
    let status = body_json(app.get("/search/status").await).await;
    assert_eq!(status["enabled"], true);

    // Every place settings are read back shows the mask
    for path in [
        "/settings/search",
        "/settings",
        "/settings/export",
        "/status",
    ] {
        let response = app.get(path).await;
        let text = body_text(response).await;
        assert!(!text.contains(KEY), "{path}: {text}");
    }

    // The mask keeps the stored key, for the stored server only
    let response = app
        .req(
            Method::PUT,
            "/settings/search",
            Some(&app.token),
            Some(json!({ "kind": "jackett", "url": "http://prowlarr.lan:9696/2/api", "api_key": "********", "limit": 20 })),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(app.state.config.read().await.search.api_key, KEY);
    assert_eq!(app.state.config.read().await.search.limit, 20);
    let response = app
        .req(
            Method::PUT,
            "/settings/search",
            Some(&app.token),
            Some(json!({ "url": "http://evil.example/1/api", "api_key": "********" })),
        )
        .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert!(!body_text(response).await.contains(KEY));
    assert_eq!(
        app.state.config.read().await.search.url,
        "http://prowlarr.lan:9696/2/api"
    );

    // The file holds it, readable by the owner only
    let path = app._dir.path().join("config.toml");
    let on_disk = std::fs::read_to_string(&path).unwrap();
    assert!(on_disk.contains("[search]") && on_disk.contains(KEY));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
    }

    // A crash report or a log line that quotes the key has it masked
    assert!(!putio_sync_core::log_redact::redact(&format!("failed with {KEY}")).contains(KEY));
    let logged = String::from_utf8_lossy(&logs.lock().unwrap()).to_string();
    assert!(!logged.contains(KEY), "the key was logged");
}

#[tokio::test]
async fn bad_settings_are_refused_and_change_nothing() {
    let app = test_app().await;
    for body in [
        json!({ "url": "ftp://prowlarr.lan/1/api" }),
        json!({ "url": "http://prowlarr.lan/1/api?apikey=abc" }),
        json!({ "url": "http://user:pw@prowlarr.lan/1/api" }),
        json!({ "url": "http://prowlarr.lan/1/api", "timeout_secs": 0 }),
        json!({ "url": "http://prowlarr.lan/1/api", "limit": 1000 }),
        json!({ "kind": "sonarr" }),
    ] {
        let response = app
            .req(
                Method::PUT,
                "/settings/search",
                Some(&app.token),
                Some(body.clone()),
            )
            .await;
        assert!(response.status().is_client_error(), "{body}");
        let text = body_text(response).await;
        assert!(
            !text.contains("abc") || !text.contains("apikey=abc"),
            "{text}"
        );
    }
    assert!(!app.state.config.read().await.search.is_configured());
    let preview = app
        .post_json(
            "/settings/search/preview",
            json!({ "url": "http://prowlarr.lan/1/api" }),
        )
        .await;
    assert_eq!(preview.status(), StatusCode::OK);
    assert!(!app.state.config.read().await.search.is_configured());
}

#[tokio::test]
async fn the_test_button_asks_for_caps_and_answers_in_fixed_sentences() {
    let mut server = mockito::Server::new_async().await;
    let caps = server
        .mock("GET", "/1/api")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("t".into(), "caps".into()),
            Matcher::UrlEncoded("apikey".into(), KEY.into()),
        ]))
        .with_body("<caps><server title=\"Prowlarr\"/><categories><category id=\"2000\" name=\"Movies\"/></categories></caps>")
        .create_async()
        .await;
    let refused = server
        .mock("GET", "/1/api")
        .match_query(Matcher::UrlEncoded("apikey".into(), "wrong".into()))
        .with_body(format!(
            "<error code=\"100\" description=\"Invalid API Key {KEY}\"/>"
        ))
        .create_async()
        .await;
    let app = test_app().await;
    let url = format!("{}/1/api", server.url());

    // Unsaved settings are tested as sent
    let ok = body_json(
        app.post_json(
            "/settings/search/test",
            json!({ "search": { "url": url, "api_key": KEY } }),
        )
        .await,
    )
    .await;
    assert_eq!(ok["ok"], true, "{ok}");
    assert_eq!(ok["server_title"], "Prowlarr");
    assert_eq!(ok["categories"], 1);
    caps.assert_async().await;
    assert!(
        !app.state.config.read().await.search.is_configured(),
        "a test saves nothing"
    );

    let bad = body_json(
        app.post_json(
            "/settings/search/test",
            json!({ "search": { "url": url, "api_key": "wrong" } }),
        )
        .await,
    )
    .await;
    assert_eq!(bad["ok"], false);
    assert_eq!(bad["message"], "The server refused the API key.");
    assert!(!bad.to_string().contains(KEY), "{bad}");
    refused.assert_async().await;

    // With nothing set and nothing sent there is nothing to ask
    let none = body_json(
        app.req(
            Method::POST,
            "/settings/search/test",
            Some(&app.token),
            None,
        )
        .await,
    )
    .await;
    assert_eq!(none["ok"], false);
    assert_eq!(none["message"], "No server address is set.");

    let invalid = app
        .post_json(
            "/settings/search/test",
            json!({ "search": { "url": "ftp://x/1/api" } }),
        )
        .await;
    assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
}
