//! A `.torrent` file added through the API on a provider that is not Put.io (feature
//! 071, step 3), against a mock Real-Debrid: the bytes go to the provider as they are.
//! Nothing here has run against a real account.

use std::time::Duration;

use base64::Engine;
use mockito::Matcher;
use putio_sync_api::handlers::transfers::add_transfer;
use putio_sync_api::models::transfers::AddTransferRequest;
use putio_sync_client::realdebrid::RealDebrid;

const TORRENT: &str = "d8:announce0:e";

#[tokio::test]
async fn the_bytes_of_an_uploaded_torrent_go_to_the_provider() {
    let mut server = mockito::Server::new_async().await;
    let put = server
        .mock("PUT", "/torrents/addTorrent")
        .match_body(Matcher::Exact(TORRENT.into()))
        .with_status(201)
        .with_body(r#"{"id":"NEW","uri":"u"}"#)
        .expect(1)
        .create_async()
        .await;
    server
        .mock("GET", "/torrents/info/NEW")
        .with_header("content-type", "application/json")
        .with_body(
            r#"{"id":"NEW","filename":"film.mkv","hash":"h","bytes":9,"host":"real-debrid.com","split":2000,"progress":0,"status":"queued","added":"2026-01-02T03:04:05.000Z","links":[],"files":[{"id":1,"path":"/film.mkv","bytes":9,"selected":1}]}"#,
        )
        .create_async()
        .await;
    let provider = RealDebrid::with_base_url("test_token".to_string(), server.url())
        .with_busy_delay(Duration::from_millis(1));

    let request: AddTransferRequest = serde_json::from_value(serde_json::json!({
        "file_data": base64::engine::general_purpose::STANDARD.encode(TORRENT),
    }))
    .unwrap();
    let transfer = add_transfer(&provider, request).await.unwrap();
    put.assert_async().await;
    assert_eq!(serde_json::to_value(&transfer).unwrap()["id"], "rd:NEW");

    // A folder is still refused: Real-Debrid has none
    let request: AddTransferRequest = serde_json::from_value(serde_json::json!({
        "file_data": base64::engine::general_purpose::STANDARD.encode(TORRENT),
        "parent_id": 7,
    }))
    .unwrap();
    assert!(add_transfer(&provider, request).await.is_err());
}
