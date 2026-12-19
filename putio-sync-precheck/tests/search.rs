//! Release search through Prowlarr or Jackett (feature 068): reading Torznab answers,
//! the client against a local mock server, and turning a result into what a provider
//! takes. Every feed here is synthetic; no real indexer or tracker is asked.

mod common;

use std::time::Duration;

use common::{file, multi, single, MB};
use mockito::Matcher;
use putio_sync_core::config::PrecheckConfig;
use putio_sync_core::rules::RuleSet;
use putio_sync_core::search::{SearchConfig, SearchKind};
use putio_sync_precheck::policy::Key;
use putio_sync_precheck::search::parse::{parse_caps, parse_search, ParseError};
use putio_sync_precheck::search::{
    magnet_for, verdict, Check, Query, SearchError, Source, Torznab, Via, MAX_ANSWER_BYTES,
};
use putio_sync_precheck::Prechecker;

const KEY: &str = "FEED-KEY-123";
const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const C: &str = "cccccccccccccccccccccccccccccccccccccccc";

fn fixture(name: &str, base: &str) -> String {
    let path = format!(
        "{}/tests/fixtures/torznab/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path)
        .unwrap()
        .replace("{BASE}", base)
}

const BASE: &str = "http://prowlarr.lan:9696";

// ---------------------------------------------------------------- reading answers

#[test]
fn a_prowlarr_feed_is_read() {
    let found = parse_search(&fixture("prowlarr.xml", BASE), 50).unwrap();
    assert_eq!(found.len(), 2);
    let first = &found[0];
    assert_eq!(first.title, "Synthetic.Show.S01E01.1080p.WEB.x264-GRP");
    assert_eq!(first.size, Some(1_500_000_000));
    assert_eq!(first.seeders, Some(42));
    assert_eq!(first.leechers, Some(8), "peers count the seeders too");
    assert_eq!(first.indexer.as_deref(), Some("Example Indexer"));
    assert_eq!(first.published, Some(1_795_256_100));
    assert_eq!(first.info_hash, None);
    assert_eq!(first.magnet, None);
    assert_eq!(
        first.link.as_deref(),
        Some("http://prowlarr.lan:9696/1/download?apikey=FEED-KEY-123&link=abc123&file=Synthetic.Show.S01E01")
    );
    let second = &found[1];
    assert_eq!(second.title, "Synthetic Film (2020) 2160p & Extras");
    assert_eq!(second.info_hash.as_deref(), Some(A));
    assert!(second
        .magnet
        .as_deref()
        .unwrap()
        .starts_with("magnet:?xt=urn:btih:aaaa"));
    assert_eq!(second.leechers, Some(0));
    // -0800 is read as a zone, not dropped
    assert_eq!(second.published, Some(1_795_190_400));
}

#[test]
fn a_jackett_feed_is_read() {
    let found = parse_search(&fixture("jackett.xml", "http://jackett.lan:9117"), 50).unwrap();
    assert_eq!(found.len(), 3);
    let album = &found[0];
    assert_eq!(album.title, "Synthetic.Album.2019.FLAC <Deluxe>");
    assert_eq!(album.indexer.as_deref(), Some("Example Tracker"));
    assert_eq!(album.info_hash.as_deref(), Some(B));
    assert!(album.magnet.is_some());
    assert_eq!(album.link, None, "a magnet is not a download link");
    assert_eq!((album.seeders, album.leechers), (Some(3), Some(6)));
    let show = &found[1];
    assert_eq!(show.info_hash.as_deref(), Some(C));
    assert_eq!(show.magnet, None);
    assert!(show
        .link
        .as_deref()
        .unwrap()
        .contains("/dl/privatetracker/"));
    assert_eq!(
        show.published,
        Some(1_793_514_600),
        "RFC 3339 dates are read too"
    );
    assert_eq!(
        found[2].link.as_deref(),
        Some("https://elsewhere.example/download/9.torrent")
    );
}

#[test]
fn the_item_cap_holds() {
    let found = parse_search(&fixture("jackett.xml", BASE), 2).unwrap();
    assert_eq!(found.len(), 2);
    assert!(parse_search(&fixture("jackett.xml", BASE), 0)
        .unwrap()
        .is_empty());
}

#[test]
fn missing_and_bad_fields_are_left_out_not_guessed() {
    let found = parse_search(&fixture("missing_fields.xml", BASE), 50).unwrap();
    // The item with no title and the empty item are dropped
    assert_eq!(found.len(), 2);
    let only = &found[0];
    assert_eq!(only.title, "Only.A.Title");
    assert_eq!(
        (only.size, only.seeders, only.leechers, only.published),
        (None, None, None, None)
    );
    assert_eq!(
        (&only.indexer, &only.info_hash, &only.magnet, &only.link),
        (&None, &None, &None, &None)
    );
    let bad = &found[1];
    assert_eq!(bad.title, "Bad.Numbers");
    assert_eq!((bad.size, bad.seeders, bad.published), (None, None, None));
    assert_eq!(bad.info_hash, None);
    assert_eq!(bad.magnet, None, "a magnet without a real hash is dropped");
    assert_eq!(bad.link, None, "only http and https links are kept");
}

#[test]
fn an_entity_bomb_or_an_external_entity_is_refused_unexpanded() {
    assert_eq!(
        parse_search(&fixture("entity_bomb.xml", BASE), 50),
        Err(ParseError::Entities)
    );
    assert_eq!(
        parse_search(&fixture("unknown_entity.xml", BASE), 50),
        Err(ParseError::Entities)
    );
    assert_eq!(
        parse_caps("<!DOCTYPE caps [<!ENTITY a SYSTEM \"file:///etc/passwd\">]><caps/>"),
        Err(ParseError::Entities)
    );
}

#[test]
fn malformed_and_foreign_documents_are_errors_or_cut_short_never_a_panic() {
    assert_eq!(
        parse_search(&fixture("malformed.xml", BASE), 50),
        Err(ParseError::Xml)
    );
    for body in ["", "not xml at all", "{\"error\": 1}"] {
        assert_eq!(parse_search(body, 50), Err(ParseError::NotFeed), "{body}");
        assert_eq!(parse_caps(body), Err(ParseError::NotFeed), "{body}");
    }
    assert_eq!(
        parse_search("<html><body>Sign in</body></html>", 50),
        Err(ParseError::NotFeed)
    );
    assert_eq!(parse_caps("<rss/>"), Err(ParseError::NotFeed));
    // A feed cut off mid-item gives what was whole
    let whole = fixture("prowlarr.xml", BASE);
    let cut = &whole[..whole.find("Synthetic Film").unwrap()];
    assert_eq!(parse_search(cut, 50).unwrap().len(), 1);
    // Bytes that are not a feed at all
    let noise: String = (0..4000u32)
        .map(|i| char::from(b'!' + (i % 90) as u8))
        .collect();
    let _ = parse_search(&noise, 50);
    let _ = parse_caps(&noise);
}

#[test]
fn nesting_deeper_than_a_feed_is_refused() {
    let deep = format!(
        "<rss><channel>{}{}</channel></rss>",
        "<a>".repeat(5000),
        "</a>".repeat(5000)
    );
    assert_eq!(parse_search(&deep, 50), Err(ParseError::Depth));
}

#[test]
fn a_huge_feed_is_cut_at_the_cap_and_long_fields_are_shortened() {
    let mut body = String::from("<rss><channel>");
    for i in 0..20_000 {
        body.push_str(&format!(
            "<item><title>Release.{i}.{}</title><size>{i}</size></item>",
            "x".repeat(40)
        ));
    }
    body.push_str("</channel></rss>");
    let found = parse_search(&body, 100).unwrap();
    assert_eq!(found.len(), 100);

    let long = format!(
        "<rss><channel><item><title>{}</title><prowlarrindexer>{}</prowlarrindexer>\
         <link>http://p.lan/{}</link></item></channel></rss>",
        "t".repeat(100_000),
        "n".repeat(5_000),
        "u".repeat(20_000)
    );
    let found = parse_search(&long, 10).unwrap();
    assert_eq!(found[0].title.chars().count(), 300);
    assert_eq!(found[0].indexer.as_ref().unwrap().chars().count(), 80);
    assert_eq!(found[0].link, None, "an over-long link is dropped");
}

#[test]
fn control_characters_never_reach_a_title() {
    let body = "<rss><channel><item><title>A\u{1b}[31mB&#7;C\nD</title></item></channel></rss>";
    let found = parse_search(body, 5).unwrap();
    assert!(
        !found[0].title.chars().any(char::is_control),
        "{:?}",
        found[0].title
    );
}

#[test]
fn the_servers_error_answer_is_an_error() {
    let key = parse_search(&fixture("error_key.xml", BASE), 50).unwrap_err();
    assert!(key.is_key());
    let other = parse_caps(&fixture("error_other.xml", BASE)).unwrap_err();
    assert!(!other.is_key());
    assert_eq!(
        other,
        ParseError::Server {
            code: 201,
            description: "Incorrect parameter (indexer is not configured)".to_string()
        }
    );
}

#[test]
fn caps_are_read() {
    let caps = parse_caps(&fixture("caps.xml", BASE)).unwrap();
    assert_eq!(caps.title.as_deref(), Some("Prowlarr"));
    assert!(caps.search);
    assert_eq!(
        caps.categories,
        vec![
            (2000, "Movies".to_string()),
            (5000, "TV".to_string()),
            (3000, "Audio".to_string())
        ]
    );
    let off = parse_caps("<caps><searching><search available=\"no\"/></searching></caps>").unwrap();
    assert!(!off.search);
}

// ---------------------------------------------------------------- the client

fn config(url: String) -> SearchConfig {
    SearchConfig {
        kind: SearchKind::Prowlarr,
        url,
        api_key: KEY.to_string(),
        timeout_secs: 5,
        limit: 50,
    }
}

fn prowlarr(server: &mockito::ServerGuard) -> Torznab {
    Torznab::new(&config(format!("{}/1/api", server.url()))).unwrap()
}

fn query(text: &str) -> Query {
    Query {
        text: text.to_string(),
        categories: Vec::new(),
    }
}

/// Nothing an error says, shown or debugged, may hold the key or a path
fn says_nothing(error: &SearchError) {
    for text in [error.to_string(), format!("{error:?}")] {
        assert!(!text.contains(KEY), "{text}");
        assert!(!text.contains("/1/api"), "{text}");
        assert!(!text.contains("127.0.0.1"), "{text}");
    }
}

#[test]
fn no_server_no_client() {
    assert_eq!(
        Torznab::new(&SearchConfig::default()).unwrap_err(),
        SearchError::NotConfigured
    );
    assert_eq!(
        Torznab::new(&config("ftp://p.lan/1/api".to_string())).unwrap_err(),
        SearchError::BadUrl
    );
}

#[test]
fn the_client_shows_only_the_servers_origin() {
    let client = Torznab::new(&config("http://prowlarr.lan:9696/1/api".to_string())).unwrap();
    assert!(client.server().starts_with("http://prowlarr.lan:9696"));
    assert!(!client.server().contains("api"));
    let debug = format!("{client:?}");
    assert!(!debug.contains(KEY) && !debug.contains("/1/api"), "{debug}");
}

#[tokio::test]
async fn caps_asks_the_feed_with_the_key() {
    let mut server = mockito::Server::new_async().await;
    let asked = server
        .mock("GET", "/1/api")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("t".into(), "caps".into()),
            Matcher::UrlEncoded("apikey".into(), KEY.into()),
        ]))
        .with_body(fixture("caps.xml", &server.url()))
        .expect(1)
        .create_async()
        .await;
    let caps = prowlarr(&server).caps().await.unwrap();
    assert_eq!(caps.title.as_deref(), Some("Prowlarr"));
    asked.assert_async().await;
}

#[tokio::test]
async fn search_sends_the_query_the_limit_and_the_categories_and_no_other_credential() {
    let mut server = mockito::Server::new_async().await;
    let asked = server
        .mock("GET", "/1/api")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("t".into(), "search".into()),
            Matcher::UrlEncoded("q".into(), "synthetic show & more".into()),
            Matcher::UrlEncoded("limit".into(), "50".into()),
            Matcher::UrlEncoded("cat".into(), "5000,5040".into()),
            Matcher::UrlEncoded("apikey".into(), KEY.into()),
        ]))
        .match_header("authorization", Matcher::Missing)
        .match_header("cookie", Matcher::Missing)
        .match_header("referer", Matcher::Missing)
        .with_body(fixture("prowlarr.xml", &server.url()))
        .expect(1)
        .create_async()
        .await;
    let client = prowlarr(&server);
    let found = client
        .search(&Query {
            text: "  synthetic show & more ".to_string(),
            categories: vec![5000, 5040],
        })
        .await
        .unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(client.via(&found[0]), Via::Link);
    assert_eq!(client.via(&found[1]), Via::Magnet);
    asked.assert_async().await;
}

#[tokio::test]
async fn a_jackett_feed_address_works_the_same() {
    let mut server = mockito::Server::new_async().await;
    let _feed = server
        .mock("GET", "/api/v2.0/indexers/all/results/torznab")
        .match_query(Matcher::UrlEncoded("apikey".into(), KEY.into()))
        .with_body(fixture("jackett.xml", &server.url()))
        .create_async()
        .await;
    let mut cfg = config(format!(
        "{}/api/v2.0/indexers/all/results/torznab",
        server.url()
    ));
    cfg.kind = SearchKind::Jackett;
    let client = Torznab::new(&cfg).unwrap();
    let found = client.search(&query("synthetic")).await.unwrap();
    assert_eq!(
        found.iter().map(|r| client.via(r)).collect::<Vec<_>>(),
        vec![Via::Magnet, Via::Hash, Via::OtherHost]
    );
}

#[tokio::test]
async fn the_limit_caps_the_results_whatever_the_server_sends() {
    let mut server = mockito::Server::new_async().await;
    let _feed = server
        .mock("GET", "/1/api")
        .match_query(Matcher::Any)
        .with_body(fixture("jackett.xml", &server.url()))
        .create_async()
        .await;
    let mut cfg = config(format!("{}/1/api", server.url()));
    cfg.limit = 1;
    let found = Torznab::new(&cfg)
        .unwrap()
        .search(&query("x"))
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
}

#[tokio::test]
async fn failures_are_told_apart_and_say_nothing_secret() {
    let mut server = mockito::Server::new_async().await;
    let client = prowlarr(&server);

    let m = server
        .mock("GET", "/1/api")
        .match_query(Matcher::Any)
        .with_status(401)
        .with_body(format!("no such key {KEY}"))
        .create_async()
        .await;
    let error = client.caps().await.unwrap_err();
    assert_eq!(error, SearchError::Key);
    says_nothing(&error);
    m.remove_async().await;

    let m = server
        .mock("GET", "/1/api")
        .match_query(Matcher::Any)
        .with_body(fixture("error_key.xml", ""))
        .create_async()
        .await;
    assert_eq!(
        client.search(&query("x")).await.unwrap_err(),
        SearchError::Key
    );
    m.remove_async().await;

    let m = server
        .mock("GET", "/1/api")
        .match_query(Matcher::Any)
        .with_status(500)
        .with_body(format!("stack trace with {KEY} at /1/api"))
        .create_async()
        .await;
    let error = client.search(&query("x")).await.unwrap_err();
    assert_eq!(error, SearchError::Status(500));
    says_nothing(&error);
    m.remove_async().await;

    let m = server
        .mock("GET", "/1/api")
        .match_query(Matcher::Any)
        .with_body("<html>Sign in</html>")
        .create_async()
        .await;
    let error = client.caps().await.unwrap_err();
    assert_eq!(error, SearchError::Parse(ParseError::NotFeed));
    says_nothing(&error);
    m.remove_async().await;

    let _m = server
        .mock("GET", "/1/api")
        .match_query(Matcher::Any)
        .with_body(fixture("entity_bomb.xml", ""))
        .create_async()
        .await;
    assert_eq!(
        client.search(&query("x")).await.unwrap_err(),
        SearchError::Parse(ParseError::Entities)
    );
}

#[tokio::test]
async fn an_answer_over_the_size_cap_is_refused() {
    let mut server = mockito::Server::new_async().await;
    let _m = server
        .mock("GET", "/1/api")
        .match_query(Matcher::Any)
        .with_body(vec![b' '; MAX_ANSWER_BYTES + 1])
        .create_async()
        .await;
    assert_eq!(
        prowlarr(&server).search(&query("x")).await.unwrap_err(),
        SearchError::TooLarge
    );
}

#[tokio::test]
async fn a_server_that_does_not_answer_times_out() {
    // A listener that accepts and then says nothing
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let held = tokio::spawn(async move {
        let mut open = Vec::new();
        while let Ok((socket, _)) = listener.accept().await {
            open.push(socket);
        }
    });
    let mut cfg = config(format!("http://127.0.0.1:{port}/1/api"));
    cfg.timeout_secs = 1;
    // Built before the clock starts: a process's first client can take seconds on macOS
    let torznab = Torznab::new(&cfg).unwrap();
    let started = std::time::Instant::now();
    let error = torznab.caps().await.unwrap_err();
    assert_eq!(error, SearchError::Timeout);
    assert!(started.elapsed() < Duration::from_secs(4));
    says_nothing(&error);
    held.abort();
}

#[tokio::test]
async fn a_server_that_is_not_there_is_unreachable() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let error = Torznab::new(&config(format!("http://127.0.0.1:{port}/1/api")))
        .unwrap()
        .caps()
        .await
        .unwrap_err();
    assert_eq!(error, SearchError::Unreachable);
    says_nothing(&error);
}

#[tokio::test]
async fn the_feed_is_not_followed_to_another_host() {
    let mut other = mockito::Server::new_async().await;
    let elsewhere = other
        .mock("GET", Matcher::Any)
        .with_body(fixture("prowlarr.xml", ""))
        .expect(0)
        .create_async()
        .await;
    let mut server = mockito::Server::new_async().await;
    let _hop = server
        .mock("GET", "/1/api")
        .match_query(Matcher::Any)
        .with_status(302)
        .with_header("location", &format!("{}/1/api", other.url()))
        .create_async()
        .await;
    assert_eq!(
        prowlarr(&server).search(&query("x")).await.unwrap_err(),
        SearchError::Redirected
    );
    elsewhere.assert_async().await;
}

#[tokio::test]
async fn cloud_metadata_is_never_a_search_server() {
    let error = Torznab::new(&config("http://169.254.169.254/1/api".to_string()))
        .unwrap()
        .caps()
        .await
        .unwrap_err();
    assert_eq!(error, SearchError::Unreachable);
}

// ---------------------------------------------------------------- adding a result

fn release(link: Option<String>) -> putio_sync_precheck::search::Release {
    putio_sync_precheck::search::Release {
        title: "Synthetic.Show.S01E01".to_string(),
        link,
        ..Default::default()
    }
}

#[tokio::test]
async fn a_magnet_or_a_hash_is_resolved_without_any_request() {
    let mut server = mockito::Server::new_async().await;
    let untouched = server
        .mock("GET", Matcher::Any)
        .expect(0)
        .create_async()
        .await;
    let client = prowlarr(&server);
    let own = format!("magnet:?xt=urn:btih:{A}&dn=x");
    let mut with_magnet = release(Some(format!("{}/1/download?link=1", server.url())));
    with_magnet.magnet = Some(own.clone());
    assert_eq!(client.resolve(&with_magnet).await, Ok(Source::Magnet(own)));

    let mut with_hash = release(Some(format!("{}/1/download?link=1", server.url())));
    with_hash.info_hash = Some(C.to_string());
    with_hash.title = "A title & more".to_string();
    let Ok(Source::Magnet(built)) = client.resolve(&with_hash).await else {
        panic!("a hash gives a magnet");
    };
    assert_eq!(built, magnet_for(C, "A title & more"));
    assert_eq!(
        putio_sync_precheck::magnet::from_magnet(&built).unwrap().0,
        C
    );
    assert!(!built.contains("& more"), "the title is encoded: {built}");
    untouched.assert_async().await;
}

#[tokio::test]
async fn a_link_on_the_server_gives_the_torrents_bytes() {
    let mut server = mockito::Server::new_async().await;
    let torrent = single("Synthetic.Show.S01E01.mkv", 700 * MB);
    let fetched = server
        .mock("GET", "/1/download")
        .match_query(Matcher::UrlEncoded("link".into(), "abc".into()))
        .match_header("authorization", Matcher::Missing)
        .with_body(torrent.clone())
        .expect(1)
        .create_async()
        .await;
    let client = prowlarr(&server);
    let link = format!("{}/1/download?apikey={KEY}&link=abc", server.url());
    assert_eq!(
        client.resolve(&release(Some(link))).await,
        Ok(Source::Torrent(torrent))
    );
    fetched.assert_async().await;
}

#[tokio::test]
async fn a_link_that_redirects_to_a_magnet_gives_the_magnet() {
    let mut server = mockito::Server::new_async().await;
    let magnet = format!("magnet:?xt=urn:btih:{B}&dn=Synthetic");
    let _hop = server
        .mock("GET", "/1/download")
        .match_query(Matcher::Any)
        .with_status(301)
        .with_header("location", &magnet)
        .create_async()
        .await;
    let client = prowlarr(&server);
    let link = format!("{}/1/download?link=abc", server.url());
    assert_eq!(
        client.resolve(&release(Some(link))).await,
        Ok(Source::Magnet(magnet))
    );
}

#[tokio::test]
async fn a_link_on_another_host_is_refused_before_any_request() {
    let mut other = mockito::Server::new_async().await;
    let untouched = other
        .mock("GET", Matcher::Any)
        .with_body(single("x.mkv", 700 * MB))
        .expect(0)
        .create_async()
        .await;
    let server = mockito::Server::new_async().await;
    let client = prowlarr(&server);
    for link in [
        format!("{}/steal.torrent", other.url()),
        "http://169.254.169.254/latest/meta-data/".to_string(),
        "http://localhost:1/x.torrent".to_string(),
        // Same host, another port or scheme: another origin
        server.url().replace("http://", "https://") + "/x.torrent",
        format!("http://user@{}/x", other.host_with_port()),
    ] {
        let wanted = release(Some(link.clone()));
        assert_eq!(client.via(&wanted), Via::OtherHost, "{link}");
        assert_eq!(
            client.resolve(&wanted).await,
            Err(SearchError::OtherHost),
            "{link}"
        );
    }
    untouched.assert_async().await;
}

#[tokio::test]
async fn a_download_redirected_off_the_server_is_not_followed() {
    let mut other = mockito::Server::new_async().await;
    let untouched = other
        .mock("GET", Matcher::Any)
        .with_body(single("x.mkv", 700 * MB))
        .expect(0)
        .create_async()
        .await;
    let mut server = mockito::Server::new_async().await;
    let _hop = server
        .mock("GET", "/1/download")
        .match_query(Matcher::Any)
        .with_status(302)
        .with_header("location", &format!("{}/x.torrent", other.url()))
        .create_async()
        .await;
    let client = prowlarr(&server);
    let link = format!("{}/1/download?link=abc", server.url());
    assert_eq!(
        client.resolve(&release(Some(link))).await,
        Err(SearchError::Redirected)
    );
    untouched.assert_async().await;
}

#[tokio::test]
async fn a_download_redirected_on_the_server_is_followed() {
    let mut server = mockito::Server::new_async().await;
    let torrent = single("x.mkv", 700 * MB);
    let _hop = server
        .mock("GET", "/1/download")
        .match_query(Matcher::Any)
        .with_status(302)
        .with_header("location", "/files/x.torrent")
        .create_async()
        .await;
    let _file = server
        .mock("GET", "/files/x.torrent")
        .with_body(torrent.clone())
        .create_async()
        .await;
    let client = prowlarr(&server);
    let link = format!("{}/1/download?link=abc", server.url());
    assert_eq!(
        client.resolve(&release(Some(link))).await,
        Ok(Source::Torrent(torrent))
    );
}

#[tokio::test]
async fn an_oversized_or_wrong_download_is_refused() {
    let mut server = mockito::Server::new_async().await;
    let _big = server
        .mock("GET", "/big")
        .with_body(vec![
            b'x';
            putio_sync_precheck::fetch::MAX_TORRENT_BYTES + 1
        ])
        .create_async()
        .await;
    let _html = server
        .mock("GET", "/html")
        .with_body("<html>Sign in to download</html>")
        .create_async()
        .await;
    let _gone = server
        .mock("GET", "/gone")
        .with_status(404)
        .create_async()
        .await;
    let client = prowlarr(&server);
    for (path, want) in [
        ("/big", SearchError::TorrentTooLarge),
        ("/html", SearchError::NotTorrent),
        ("/gone", SearchError::Fetch),
    ] {
        let error = client
            .resolve(&release(Some(format!("{}{path}", server.url()))))
            .await
            .unwrap_err();
        assert_eq!(error, want, "{path}");
        says_nothing(&error);
    }
    assert_eq!(
        client.resolve(&release(None)).await,
        Err(SearchError::NoSource)
    );
}

// ---------------------------------------------------------------- the 042 verdict

fn prechecker(config: PrecheckConfig) -> Prechecker {
    let rules = RuleSet::from_config(&putio_sync_core::config::Config::default().download);
    Prechecker::new(config, rules)
}

/// No cache is asked in these tests
fn offline() -> PrecheckConfig {
    PrecheckConfig {
        magnet_lookup: false,
        ..Default::default()
    }
}

const LIMIT: Duration = Duration::from_secs(3);

#[tokio::test]
async fn a_torrent_is_judged_from_its_own_files() {
    let checker = prechecker(offline());
    let policy = checker.policy("", Key::Category(""));
    let video = Source::Torrent(single("Synthetic.Show.S01E01.mkv", 700 * MB));
    assert_eq!(
        verdict(&checker, &policy, &video, LIMIT).await,
        Check::Passed
    );
    let junk = Source::Torrent(multi(
        "Synthetic.Show.S01E01",
        vec![file(&["Synthetic.Show.S01E01.mkv.exe"], 700 * MB)],
    ));
    let judged = verdict(&checker, &policy, &junk, LIMIT).await;
    assert_eq!(judged.as_str(), "rejected");
    assert!(!judged.message().unwrap().is_empty());
}

#[tokio::test]
async fn a_magnet_no_cache_knows_is_unknown_never_rejected() {
    let checker = prechecker(offline());
    let policy = checker.policy("", Key::Category(""));
    let magnet = Source::Magnet(magnet_for(A, "x"));
    assert_eq!(
        verdict(&checker, &policy, &magnet, LIMIT).await,
        Check::Unknown("off")
    );
}

#[tokio::test]
async fn a_magnet_a_cache_knows_is_judged_from_the_cached_files() {
    let mut cache = mockito::Server::new_async().await;
    let torrent = multi("Junk", vec![file(&["setup.exe"], 700 * MB)]);
    let hash = putio_sync_precheck::metainfo::info_hash(&torrent)
        .unwrap()
        .0;
    let _hit = cache
        .mock(
            "GET",
            format!("/t/{}.torrent", hash.to_uppercase()).as_str(),
        )
        .with_body(torrent)
        .create_async()
        .await;
    let _lower = cache
        .mock("GET", format!("/t/{hash}.torrent").as_str())
        .with_body(multi("Junk", vec![file(&["setup.exe"], 700 * MB)]))
        .create_async()
        .await;
    let checker = prechecker(PrecheckConfig {
        caches: vec![format!("{}/t/{{hash}}.torrent", cache.url())],
        ..Default::default()
    });
    let policy = checker.policy("", Key::Category(""));
    let magnet = Source::Magnet(magnet_for(&hash, "Junk"));
    assert_eq!(
        verdict(&checker, &policy, &magnet, LIMIT).await.as_str(),
        "rejected"
    );
}

#[tokio::test]
async fn with_the_check_off_nothing_is_judged() {
    let checker = prechecker(PrecheckConfig {
        enabled: false,
        ..offline()
    });
    let policy = checker.policy("", Key::Category(""));
    let junk = Source::Torrent(multi("J", vec![file(&["setup.exe"], 700 * MB)]));
    assert_eq!(verdict(&checker, &policy, &junk, LIMIT).await, Check::Off);
}
