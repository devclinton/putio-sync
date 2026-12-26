//! `putio-sync transfers add` checks every source before it signs in or sends anything,
//! and says what is wrong with one: a .torrent file that is not there is "not found", not
//! an "invalid source" (plan 62)

use assert_cmd::Command;
use assert_fs::prelude::*;
use predicates::prelude::*;

const MAGNET: &str = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567";

/// `transfers add <sources>` with a config that has no sign-in, so a run that gets past
/// the check of the sources fails on that instead
fn add(dir: &assert_fs::TempDir, sources: &[&str]) -> assert_cmd::assert::Assert {
    let config = dir.child("config.toml");
    config
        .write_str("[auth]\nauth_method = \"Token\"\n")
        .unwrap();
    let mut cmd = Command::cargo_bin("putio-sync").unwrap();
    for name in ["PUTIO_SYNC_LANG", "LANGUAGE", "LC_ALL", "LC_MESSAGES"] {
        cmd.env_remove(name);
    }
    cmd.env("LANG", "C")
        .env("HOME", dir.path())
        .env_remove("PUTIO_SYNC_CONFIG")
        .env_remove("RUST_LOG")
        .current_dir(dir.path())
        .arg("--config")
        .arg(config.path())
        .args(["transfers", "add"])
        .args(sources);
    cmd.assert()
}

#[test]
fn a_torrent_file_that_is_not_there_is_not_found() {
    let dir = assert_fs::TempDir::new().unwrap();
    add(&dir, &["typo.torrent"])
        .failure()
        .stderr(predicate::str::contains("File not found: typo.torrent"))
        .stderr(predicate::str::contains("Invalid source").not());
}

#[test]
fn a_bad_source_stops_the_run_before_the_good_ones_are_sent() {
    let dir = assert_fs::TempDir::new().unwrap();
    // The magnet link is fine, so only the check of the second source can fail here:
    // signing in would fail with another message
    add(&dir, &[MAGNET, "typo.torrent"])
        .failure()
        .stderr(predicate::str::contains("File not found: typo.torrent"));
}

#[test]
fn a_folder_and_a_file_of_another_kind_each_get_their_own_message() {
    let dir = assert_fs::TempDir::new().unwrap();
    dir.child("drop").create_dir_all().unwrap();
    dir.child("notes.txt").write_str("x").unwrap();
    add(&dir, &["drop"])
        .failure()
        .stderr(predicate::str::contains("is a folder"))
        .stderr(predicate::str::contains("--watch"));
    add(&dir, &["notes.txt"])
        .failure()
        .stderr(predicate::str::contains(
            "notes.txt is not a .torrent or .magnet file",
        ));
    add(&dir, &["not-a-link"])
        .failure()
        .stderr(predicate::str::contains("Invalid source: 'not-a-link'"));
}

#[test]
fn good_sources_pass_the_check() {
    let dir = assert_fs::TempDir::new().unwrap();
    dir.child("Film.TORRENT").write_str("d4:infoe").unwrap();
    // Past the check, the run stops at the missing sign-in
    add(&dir, &[MAGNET, "Film.TORRENT"])
        .failure()
        .stderr(predicate::str::contains("File not found").not())
        .stderr(predicate::str::contains("Invalid source").not())
        .stderr(predicate::str::contains("not a .torrent file").not());
}

/// A .magnet file is a text file that holds one magnet link (plan 63)
#[test]
fn a_magnet_file_is_checked_like_a_torrent_file_and_must_hold_a_link() {
    let dir = assert_fs::TempDir::new().unwrap();
    add(&dir, &["typo.magnet"])
        .failure()
        .stderr(predicate::str::contains("File not found: typo.magnet"));

    dir.child("empty.magnet").write_str("\n").unwrap();
    dir.child("page.magnet")
        .write_str("https://example.invalid/film")
        .unwrap();
    for name in ["empty.magnet", "page.magnet"] {
        add(&dir, &[MAGNET, name])
            .failure()
            .stderr(predicate::str::contains(name))
            .stderr(predicate::str::contains("does not hold a magnet link"));
    }

    // A good one gets past the check, to the missing sign-in
    dir.child("Film.MAGNET")
        .write_str(&format!("{MAGNET}\n"))
        .unwrap();
    add(&dir, &["Film.MAGNET"])
        .failure()
        .stderr(predicate::str::contains("does not hold a magnet link").not())
        .stderr(predicate::str::contains("not a .torrent").not())
        .stderr(predicate::str::contains("Invalid source").not());
}
