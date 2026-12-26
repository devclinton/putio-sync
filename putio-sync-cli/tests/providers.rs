//! The one-shot commands on the provider interface with `--provider` (feature 071, step
//! 8). Real-Debrid is a mock server (`PUTIO_SYNC_REAL_DEBRID_URL`); nothing here has met
//! a real account.

use assert_cmd::Command;
use mockito::{Matcher, Server, ServerGuard};
use predicates::prelude::*;

const TOKEN: &str = "rd-cli-token-5c1e";
const NOT_AVAILABLE: &str = "not available with the provider in use (Real-Debrid)";

fn cli(server: &ServerGuard) -> Command {
    let mut cmd = Command::cargo_bin("putio-sync").unwrap();
    cmd.env_remove("PUTIO_SYNC_CONFIG")
        .env_remove("PUTIO_SYNC_PUTIO_TOKEN")
        .env("PUTIO_SYNC_REAL_DEBRID_URL", server.url())
        .env("PUTIO_SYNC_LANG", "en");
    cmd
}

/// A config with Real-Debrid as the only provider
fn config(dir: &tempfile::TempDir) -> std::path::PathBuf {
    let path = dir.path().join("config.toml");
    let log = dir.path().join("logs").join("putio-sync.log");
    std::fs::write(
        &path,
        format!(
            "[logging]\nfile = '{}'\n\n[provider]\nname = \"real-debrid\"\n\n[auth]\nauth_method = \"Token\"\ntoken = \"{TOKEN}\"\n",
            log.display()
        ),
    )
    .unwrap();
    path
}

fn listed(id: &str, name: &str, status: &str) -> String {
    format!(
        r#"{{"id":"{id}","filename":"{name}","hash":"h","bytes":30,"host":"real-debrid.com","split":2000,"progress":100,"status":"{status}","added":"2026-01-02T03:04:05.000Z","links":["https://real-debrid.com/d/{id}0"],"ended":"2026-01-02T04:00:00.000Z","speed":7,"seeders":3}}"#
    )
}

async fn get(server: &mut ServerGuard, path: &str, body: String) -> mockito::Mock {
    server
        .mock("GET", path)
        .match_query(Matcher::Any)
        .match_header("authorization", format!("Bearer {TOKEN}").as_str())
        .with_header("content-type", "application/json")
        .with_body(body)
        .create_async()
        .await
}

/// Run `args` in a thread of its own: the mock server lives on the test's runtime
async fn run(cmd: Command, args: &[&str]) -> assert_cmd::assert::Assert {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    tokio::task::spawn_blocking(move || {
        let mut cmd = cmd;
        cmd.args(&args).assert()
    })
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn transfers_are_listed_from_real_debrid_with_no_provider_field_for_one_provider() {
    let mut server = Server::new_async().await;
    let dir = tempfile::tempdir().unwrap();
    let path = config(&dir);
    get(
        &mut server,
        "/torrents",
        format!("[{}]", listed("ABC", "Film.2020.mkv", "downloading")),
    )
    .await;

    let mut cmd = cli(&server);
    cmd.arg("--config").arg(&path);
    let out = run(cmd, &["transfers", "list", "-o", "json"])
        .await
        .success();
    let stdout = String::from_utf8_lossy(&out.get_output().stdout).to_string();
    assert!(stdout.contains("rd:ABC"), "{stdout}");
    assert!(stdout.contains("Film.2020.mkv"), "{stdout}");
    assert!(!stdout.contains("\"provider\""), "{stdout}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_transfer_is_cancelled_on_real_debrid_by_its_id() {
    let mut server = Server::new_async().await;
    let dir = tempfile::tempdir().unwrap();
    let path = config(&dir);
    // Real-Debrid is asked first whether the torrent is still downloading
    let one = listed("ABC", "Film.2020.mkv", "downloading");
    get(
        &mut server,
        "/torrents/info/ABC",
        format!(
            r#"{},"original_filename":"Film.2020.mkv","files":[{{"id":1,"path":"/Film.2020.mkv","bytes":30,"selected":1}}]}}"#,
            one.trim_end_matches('}')
        ),
    )
    .await;
    let deleted = server
        .mock("DELETE", "/torrents/delete/ABC")
        .match_header("authorization", format!("Bearer {TOKEN}").as_str())
        .with_status(204)
        .create_async()
        .await;

    let mut cmd = cli(&server);
    cmd.arg("--config").arg(&path);
    run(cmd, &["transfers", "cancel", "rd:ABC", "--yes"])
        .await
        .success()
        .stdout(predicate::str::contains("Successfully cancelled 1"));
    deleted.assert_async().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn free_space_says_real_debrid_has_no_quota_and_what_it_has() {
    let mut server = Server::new_async().await;
    let dir = tempfile::tempdir().unwrap();
    let path = config(&dir);
    get(
        &mut server,
        "/user",
        r#"{"id":7,"username":"ada","email":"a@b.c","type":"premium","premium":172800}"#.into(),
    )
    .await;
    get(
        &mut server,
        "/torrents/activeCount",
        r#"{"nb":3,"limit":25}"#.into(),
    )
    .await;

    let mut cmd = cli(&server);
    cmd.arg("--config").arg(&path);
    run(cmd, &["files", "free-space", "--dry-run"])
        .await
        .success()
        .stdout(predicate::str::contains("Real-Debrid has no storage quota"))
        .stdout(predicate::str::contains("Active torrents: 3 of 25"))
        .stdout(predicate::str::contains("Premium days left: 2"));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_still_putio_only_is_refused_before_anything_is_asked() {
    let server = Server::new_async().await;
    let dir = tempfile::tempdir().unwrap();
    let path = config(&dir);
    for args in [
        &["files", "clean-empty", "--dry-run"][..],
        &["files", "list", "Movies"][..],
    ] {
        let mut cmd = cli(&server);
        cmd.arg("--config").arg(&path);
        run(cmd, args)
            .await
            .failure()
            .stderr(predicate::str::contains(NOT_AVAILABLE));
    }
    // No request reached the mock: nothing was mocked, and an unmatched request is a 501
    // the commands above would have reported instead
}

/// A torrent's info page, with `files` as `(id, path, bytes, selected)`
fn info(id: &str, status: &str, hash: &str, files: &[(i64, &str, i64, u8)]) -> String {
    let files: Vec<String> = files
        .iter()
        .map(|(id, path, bytes, selected)| {
            format!(r#"{{"id":{id},"path":"{path}","bytes":{bytes},"selected":{selected}}}"#)
        })
        .collect();
    listed(id, "pack", status)
        .replace(r#""hash":"h""#, &format!(r#""hash":"{hash}""#))
        .trim_end_matches('}')
        .to_string()
        + &format!(
            r#","original_filename":"pack","files":[{}]}}"#,
            files.join(",")
        )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_real_debrid_torrent_is_retried_by_adding_it_again() {
    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";
    let mut server = Server::new_async().await;
    let dir = tempfile::tempdir().unwrap();
    let path = config(&dir);
    get(
        &mut server,
        "/torrents/info/DEAD",
        info("DEAD", "dead", HASH, &[]),
    )
    .await;
    get(&mut server, "/torrents", "[]".to_string()).await;
    let removed = server
        .mock("DELETE", "/torrents/delete/DEAD")
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    let added = server
        .mock("POST", "/torrents/addMagnet")
        .match_body(Matcher::UrlEncoded(
            "magnet".into(),
            format!("magnet:?xt=urn:btih:{HASH}"),
        ))
        .with_status(201)
        .with_body(r#"{"id":"AGAIN","uri":"u"}"#)
        .expect(1)
        .create_async()
        .await;
    get(
        &mut server,
        "/torrents/info/AGAIN",
        info(
            "AGAIN",
            "waiting_files_selection",
            HASH,
            &[(1, "/e1.mkv", 10, 0)],
        ),
    )
    .await;
    server
        .mock("POST", "/torrents/selectFiles/AGAIN")
        .with_status(204)
        .create_async()
        .await;

    let mut cmd = cli(&server);
    cmd.arg("--config").arg(&path);
    run(cmd, &["transfers", "retry", "rd:DEAD"])
        .await
        .success()
        .stdout(predicate::str::contains("added again as rd:AGAIN"));
    removed.assert_async().await;
    added.assert_async().await;
}

const FILE_HASH: &str = "89abcdef0123456789abcdef0123456789abcdef";

/// What Real-Debrid is asked when the magnet link of [`FILE_HASH`] is added; the mock
/// returned is the add itself, expected once
async fn magnet_add(server: &mut ServerGuard) -> mockito::Mock {
    get(server, "/torrents", "[]".to_string()).await;
    let added = server
        .mock("POST", "/torrents/addMagnet")
        .match_body(Matcher::UrlEncoded(
            "magnet".into(),
            format!("magnet:?xt=urn:btih:{FILE_HASH}"),
        ))
        .with_status(201)
        .with_body(r#"{"id":"FROMFILE","uri":"u"}"#)
        .expect(1)
        .create_async()
        .await;
    get(
        server,
        "/torrents/info/FROMFILE",
        info(
            "FROMFILE",
            "waiting_files_selection",
            FILE_HASH,
            &[(1, "/film.mkv", 10, 0)],
        ),
    )
    .await;
    server
        .mock("POST", "/torrents/selectFiles/FROMFILE")
        .with_status(204)
        .create_async()
        .await;
    added
}

/// Plan 63: the docs have always said `transfers add movie.magnet` works
#[tokio::test(flavor = "multi_thread")]
async fn a_magnet_file_is_added_as_the_link_it_holds() {
    let mut server = Server::new_async().await;
    let dir = tempfile::tempdir().unwrap();
    let path = config(&dir);
    let magnet = dir.path().join("Film.magnet");
    std::fs::write(&magnet, format!("\n  magnet:?xt=urn:btih:{FILE_HASH}\n")).unwrap();
    let added = magnet_add(&mut server).await;

    let mut cmd = cli(&server);
    cmd.arg("--config").arg(&path);
    run(cmd, &["transfers", "add", magnet.to_str().unwrap()])
        .await
        .success();
    added.assert_async().await;
}

/// `--watch` without `--daemon` adds the .magnet files of the folder too
#[tokio::test(flavor = "multi_thread")]
async fn a_watched_folder_is_scanned_once_for_magnet_files_too() {
    let mut server = Server::new_async().await;
    let dir = tempfile::tempdir().unwrap();
    let path = config(&dir);
    let drop = dir.path().join("drop");
    std::fs::create_dir(&drop).unwrap();
    std::fs::write(
        drop.join("film.magnet"),
        format!("magnet:?xt=urn:btih:{FILE_HASH}"),
    )
    .unwrap();
    std::fs::write(drop.join("notes.txt"), "not a transfer").unwrap();
    let added = magnet_add(&mut server).await;

    let mut cmd = cli(&server);
    cmd.arg("--config").arg(&path);
    run(
        cmd,
        &["transfers", "add", "--watch", drop.to_str().unwrap()],
    )
    .await
    .success()
    .stdout(predicate::str::contains(
        "Found 1 .torrent or .magnet file(s)",
    ));
    added.assert_async().await;
}

/// A .magnet file with no link in it does not stop the scan: the files after it are
/// still added, and the run ends with an error that says one was skipped
#[tokio::test(flavor = "multi_thread")]
async fn a_magnet_file_with_no_link_is_skipped_and_the_scan_goes_on() {
    let mut server = Server::new_async().await;
    let dir = tempfile::tempdir().unwrap();
    let path = config(&dir);
    let drop = dir.path().join("drop");
    std::fs::create_dir(&drop).unwrap();
    // Sorted by name, the bad one comes first
    std::fs::write(drop.join("a-empty.magnet"), "").unwrap();
    std::fs::write(
        drop.join("b-film.MAGNET"),
        format!("magnet:?xt=urn:btih:{FILE_HASH}"),
    )
    .unwrap();
    let added = magnet_add(&mut server).await;

    let mut cmd = cli(&server);
    cmd.arg("--config").arg(&path);
    run(
        cmd,
        &["transfers", "add", "--watch", drop.to_str().unwrap()],
    )
    .await
    .failure()
    .stderr(predicate::str::contains("a-empty.magnet"))
    .stderr(predicate::str::contains("does not hold a magnet link"))
    .stderr(predicate::str::contains(
        "1 file(s) in the watched folders were skipped",
    ));
    added.assert_async().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_provider_that_is_not_in_use_or_unknown_is_refused() {
    let server = Server::new_async().await;
    let dir = tempfile::tempdir().unwrap();
    let path = config(&dir);

    let mut cmd = cli(&server);
    cmd.arg("--config").arg(&path);
    run(cmd, &["transfers", "list", "--provider", "putio"])
        .await
        .failure()
        .stderr(predicate::str::contains("not a provider in use"));

    let mut cmd = cli(&server);
    cmd.arg("--config").arg(&path);
    run(cmd, &["files", "list", "--provider", "nowhere"])
        .await
        .failure()
        .stderr(predicate::str::contains("nowhere"));
}
