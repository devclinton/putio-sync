//! `putio-sync search` (feature 068) against a local mock of a Torznab feed. No real
//! indexer or tracker is asked.

use assert_cmd::Command;
use mockito::{Matcher, Server};
use predicates::prelude::*;

const KEY: &str = "cli-torznab-key-7f3a";
const FEED: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:torznab="http://torznab.com/schemas/2015/feed">
  <channel>
    <item>
      <title>Free.Film.2020.1080p</title>
      <size>1500000000</size>
      <pubDate>Mon, 02 Nov 2026 10:00:00 +0000</pubDate>
      <prowlarrindexer id="1">Indexer One</prowlarrindexer>
      <link>LINK</link>
      <torznab:attr name="seeders" value="42"/>
      <torznab:attr name="infohash" value="0123456789abcdef0123456789abcdef01234567"/>
    </item>
    <item>
      <title>Other.Thing</title>
      <link>http://elsewhere.example/dl/1.torrent</link>
    </item>
  </channel>
</rss>"#;

fn cli() -> Command {
    let mut cmd = Command::cargo_bin("putio-sync").unwrap();
    cmd.env_remove("PUTIO_SYNC_CONFIG")
        .env_remove("PUTIO_SYNC_SEARCH_API_KEY")
        .env("PUTIO_SYNC_LANG", "en");
    cmd
}

fn config(dir: &tempfile::TempDir, search: &str) -> std::path::PathBuf {
    let path = dir.path().join("config.toml");
    let log = dir.path().join("logs");
    std::fs::write(
        &path,
        format!(
            "[logging]\nfile = \"{}\"\n\n{search}",
            log.join("putio-sync.log").display()
        ),
    )
    .unwrap();
    path
}

#[test]
fn search_lists_results_and_never_prints_the_key_or_a_link() {
    let mut server = Server::new();
    let feed = FEED.replace(
        "LINK",
        &format!("{}/1/download?apikey={KEY}&amp;file=x", server.url()),
    );
    let mock = server
        .mock("GET", "/1/api")
        .match_query(Matcher::AllOf(vec![
            Matcher::UrlEncoded("t".into(), "search".into()),
            Matcher::UrlEncoded("q".into(), "free film".into()),
            Matcher::UrlEncoded("apikey".into(), KEY.into()),
        ]))
        .with_body(feed)
        .create();
    let dir = tempfile::tempdir().unwrap();
    let path = config(
        &dir,
        &format!(
            "[search]\nurl = \"{}/1/api\"\napi_key = \"{KEY}\"\n",
            server.url()
        ),
    );

    let out = cli()
        .args(["-c", path.to_str().unwrap(), "search", "free", "film"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Free.Film.2020.1080p"))
        .stdout(predicate::str::contains("Indexer One"))
        .stdout(predicate::str::contains("42"))
        .stdout(predicate::str::contains("Other.Thing"))
        .get_output()
        .clone();
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!all.contains(KEY), "the key was printed");
    assert!(!all.contains("download?"), "a link was printed");

    let out = cli()
        .args([
            "-c",
            path.to_str().unwrap(),
            "search",
            "--json",
            "free",
            "film",
        ])
        .assert()
        .success()
        .get_output()
        .clone();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!text.contains(KEY) && !text.contains("magnet:"), "{text}");
    let rows: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 2);
    assert_eq!(rows[0]["n"], 1);
    assert_eq!(rows[0]["seeders"], 42);
    assert_eq!(rows[0]["via"], "hash");
    assert_eq!(rows[0]["addable"], true);
    // A link on another host is never fetched
    assert_eq!(rows[1]["via"], "other_host");
    assert_eq!(rows[1]["addable"], false);
    mock.expect(2).assert();

    // Anything the logs kept is free of the key too
    for entry in std::fs::read_dir(dir.path().join("logs"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let log = std::fs::read_to_string(entry.path()).unwrap_or_default();
        assert!(
            !log.contains(KEY),
            "the key is in {}",
            entry.path().display()
        );
    }
}

#[test]
fn search_without_a_server_says_how_to_set_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = config(&dir, "");
    cli()
        .args(["-c", path.to_str().unwrap(), "search", "anything"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("Release search is not set up"));
}

#[test]
fn a_refused_key_fails_without_printing_it() {
    let mut server = Server::new();
    server
        .mock("GET", "/1/api")
        .match_query(Matcher::Any)
        .with_body(r#"<?xml version="1.0"?><error code="100" description="Invalid API Key"/>"#)
        .create();
    let dir = tempfile::tempdir().unwrap();
    let path = config(
        &dir,
        &format!(
            "[search]\nurl = \"{}/1/api\"\napi_key = \"{KEY}\"\n",
            server.url()
        ),
    );
    let out = cli()
        .args(["-c", path.to_str().unwrap(), "-v", "search", "x"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("The search failed"))
        .get_output()
        .clone();
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!all.contains(KEY), "{all}");
}
