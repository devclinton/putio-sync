//! `putio-sync history` and `putio-sync stat` read the download history in the database
//! beside the config. Dates are whole UTC days and `--until` includes its day; the
//! footer of `history` counts what the filters match; an output format the command does
//! not have is refused (plan 65).

use assert_cmd::Command;
use assert_fs::prelude::*;
use chrono::{TimeZone, Utc};
use predicates::prelude::*;
use putio_sync_db::models::HistoryAction;
use putio_sync_db::Database;

const MB: i64 = 1024 * 1024;

/// A config in a temporary folder with its database beside it
struct Home {
    dir: assert_fs::TempDir,
}

impl Home {
    fn empty() -> Self {
        let dir = assert_fs::TempDir::new().unwrap();
        let downloads = dir.child("downloads");
        downloads.create_dir_all().unwrap();
        dir.child("config.toml")
            .write_str(&format!(
                "[download]\ntarget_directory = {:?}\n",
                downloads.path()
            ))
            .unwrap();
        Self { dir }
    }

    /// Four downloads in January 2025 (UTC) and one delete made now:
    ///
    /// | day   | time  | file             | size  | seconds |
    /// |-------|-------|------------------|-------|---------|
    /// | 14th  | 10:00 | old.mkv          | 10 MB | 10      |
    /// | 15th  | 00:00 | midnight.mkv     | 20 MB | 10      |
    /// | 15th  | 23:30 | late, show.MP4   | 30 MB | 10      |
    /// | 16th  | 01:00 | next.srt         | 1 MB  | 1       |
    async fn seeded() -> Self {
        let home = Self::empty();
        let db = Database::new(&home.dir.path().join(".putiosync.db"))
            .await
            .unwrap();
        let history = db.history();
        for (id, name, size, seconds, (day, hour, minute)) in [
            (1, "old.mkv", 10 * MB, 10, (14, 10, 0)),
            (2, "midnight.mkv", 20 * MB, 10, (15, 0, 0)),
            (3, "late, show.MP4", 30 * MB, 10, (15, 23, 30)),
            (4, "next.srt", MB, 1, (16, 1, 0)),
        ] {
            history
                .insert_download_at(
                    id,
                    name,
                    size,
                    Some(seconds),
                    Some(size / seconds),
                    Utc.with_ymd_and_hms(2025, 1, day, hour, minute, 0).unwrap(),
                )
                .await
                .unwrap();
        }
        history
            .insert(1, "old.mkv", 10 * MB, HistoryAction::Deleted, None, None)
            .await
            .unwrap();
        home
    }

    fn run(&self, args: &[&str]) -> assert_cmd::assert::Assert {
        let mut cmd = Command::cargo_bin("putio-sync").unwrap();
        // English, whatever the machine running the tests speaks
        for name in ["PUTIO_SYNC_LANG", "LANGUAGE", "LC_ALL", "LC_MESSAGES"] {
            cmd.env_remove(name);
        }
        cmd.env("LANG", "C")
            .env("HOME", self.dir.path())
            .env_remove("PUTIO_SYNC_CONFIG")
            .env_remove("RUST_LOG")
            .arg("--config")
            .arg(self.dir.path().join("config.toml"))
            .args(args);
        cmd.assert()
    }

    fn json(&self, args: &[&str]) -> serde_json::Value {
        let out = self.run(args).success().get_output().stdout.clone();
        serde_json::from_slice(&out).expect("the command printed JSON only")
    }

    /// The file names `history` lists with `args`, in the order printed
    fn names(&self, args: &[&str]) -> Vec<String> {
        let mut all = vec!["history", "-o", "json"];
        all.extend_from_slice(args);
        self.json(&all)
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["filename"].as_str().unwrap().to_string())
            .collect()
    }
}

#[tokio::test]
async fn history_lists_every_entry_newest_first() {
    let home = Home::seeded().await;
    assert_eq!(
        home.names(&[]),
        [
            "old.mkv",
            "next.srt",
            "late, show.MP4",
            "midnight.mkv",
            "old.mkv"
        ]
    );
    let entries = home.json(&["history", "-o", "json"]);
    assert_eq!(entries[0]["action"], "deleted");
    assert!(entries[0].get("speed").is_none());
    assert_eq!(entries[1]["action"], "downloaded");
    assert_eq!(entries[1]["timestamp"], "2025-01-16 01:00:00");
    assert_eq!(entries[1]["size"], "1.00 MB");

    home.run(&["history"])
        .success()
        .stdout(predicate::str::contains("midnight.mkv"))
        .stdout(predicate::str::contains("Showing 1 - 5 of 5 entries"))
        .stdout(predicate::str::contains("--offset").not());
}

#[tokio::test]
async fn history_filters_by_action_and_refuses_one_it_does_not_know() {
    let home = Home::seeded().await;
    assert_eq!(home.names(&["--action", "deleted"]), ["old.mkv"]);
    assert_eq!(home.names(&["--action", "downloaded"]).len(), 4);
    home.run(&["history", "--action", "deleted"])
        .success()
        .stdout(predicate::str::contains("Showing 1 - 1 of 1 entries"));
    home.run(&["history", "--action", "moved"])
        .failure()
        .stderr(predicate::str::contains("moved"));
}

#[tokio::test]
async fn history_until_includes_its_day_and_since_starts_at_midnight() {
    let home = Home::seeded().await;
    assert_eq!(
        home.names(&["--since", "2025-01-15", "--until", "2025-01-15"]),
        ["late, show.MP4", "midnight.mkv"]
    );
    assert_eq!(
        home.names(&["--until", "2025-01-14"]),
        ["old.mkv"],
        "the delete made today is after the 14th"
    );
    assert_eq!(home.names(&["--since", "2025-01-16"]).len(), 2);
    // The other ways of writing a date
    assert_eq!(
        home.names(&["--since", "2025/01/15", "--until", "15-Jan-2025"]),
        ["late, show.MP4", "midnight.mkv"]
    );
    assert_eq!(
        home.names(&["--action", "downloaded", "--since", "01/16/2025"]),
        ["next.srt"]
    );
}

#[tokio::test]
async fn the_history_footer_counts_what_the_filters_match() {
    let home = Home::seeded().await;
    home.run(&["history", "--since", "2025-01-15", "--until", "2025-01-15"])
        .success()
        .stdout(predicate::str::contains("Showing 1 - 2 of 2 entries"))
        .stdout(predicate::str::contains("--offset").not());
    home.run(&[
        "history",
        "--since",
        "2025-01-14",
        "--until",
        "2025-01-16",
        "-n",
        "1",
    ])
    .success()
    .stdout(predicate::str::contains("next.srt"))
    .stdout(predicate::str::contains("Showing 1 - 1 of 4 entries"))
    .stdout(predicate::str::contains("--offset"));
    home.run(&["history", "--since", "2030-01-01"])
        .success()
        .stdout(predicate::str::contains("No history entries found"))
        .stdout(predicate::str::contains("Showing 0 - 0 of 0 entries"));
}

#[tokio::test]
async fn history_pages_with_limit_and_offset() {
    let home = Home::seeded().await;
    assert_eq!(
        home.names(&["-n", "2", "--offset", "1"]),
        ["next.srt", "late, show.MP4"]
    );
    home.run(&["history", "-n", "2", "--offset", "1"])
        .success()
        .stdout(predicate::str::contains("Showing 2 - 3 of 5 entries"))
        .stdout(predicate::str::contains("--offset"));
    assert!(home.names(&["--offset", "5"]).is_empty());
}

#[tokio::test]
async fn history_as_csv_quotes_a_name_with_a_comma() {
    let home = Home::seeded().await;
    let out = home.run(&["history", "-o", "csv"]).success();
    let text = String::from_utf8(out.get_output().stdout.clone()).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "Timestamp,Action,Filename,Size,Speed,Duration");
    assert_eq!(lines.len(), 6, "{text}");
    assert_eq!(
        lines[3],
        "2025-01-15 23:30:00,downloaded,\"late, show.MP4\",30.00 MB,3.00 MB/s,10s"
    );
    assert!(lines[1].ends_with("old.mkv,10.00 MB,,"), "{}", lines[1]);
}

#[tokio::test]
async fn a_date_that_is_not_a_date_is_refused_by_both_commands() {
    let home = Home::seeded().await;
    for args in [
        &["history", "--since", "yesterday"][..],
        &["history", "--until", "2025-13-01"],
        &["stat", "--since", "yesterday"],
        &["stat", "--until", "2025-02-30"],
    ] {
        home.run(args)
            .failure()
            .stdout(predicate::str::is_empty())
            .stderr(predicate::str::contains("Invalid date format"))
            .stderr(predicate::str::contains(args[2]));
    }
}

#[tokio::test]
async fn an_output_format_the_command_does_not_have_is_refused() {
    let home = Home::seeded().await;
    for args in [
        &["history", "-o", "xml"][..],
        &["history", "--output", "JSON"],
        &["stat", "-o", "csv"],
        &["stat", "-o", "yaml"],
    ] {
        home.run(args)
            .failure()
            .stdout(predicate::str::is_empty())
            .stderr(predicate::str::contains(args[2]));
    }
}

#[tokio::test]
async fn stat_sums_the_downloads_and_leaves_deletes_out() {
    let home = Home::seeded().await;
    let stats = home.json(&["stat", "-o", "json"]);
    assert_eq!(stats["total_downloads"], 4);
    assert_eq!(stats["total_bytes"], 61 * MB);
    assert_eq!(stats["total_seconds"], 31);
    let speed = stats["average_speed"].as_f64().unwrap();
    assert!((speed - (61 * MB) as f64 / 31.0).abs() < 1.0, "{speed}");
    assert!(stats.get("by_extension").is_none());

    home.run(&["stat"])
        .success()
        .stdout(predicate::str::contains("Download Statistics"))
        .stdout(predicate::str::contains("61.00 MB"));
}

#[tokio::test]
async fn stat_until_includes_its_day_and_since_starts_at_midnight() {
    let home = Home::seeded().await;
    let day = home.json(&[
        "stat",
        "--since",
        "2025-01-15",
        "--until",
        "2025-01-15",
        "-o",
        "json",
    ]);
    assert_eq!(day["total_downloads"], 2);
    assert_eq!(day["total_bytes"], 50 * MB);

    let to_14th = home.json(&["stat", "--until", "2025-01-14", "-o", "json"]);
    assert_eq!(to_14th["total_downloads"], 1);
    let from_16th = home.json(&["stat", "--since", "2025-01-16", "-o", "json"]);
    assert_eq!(from_16th["total_downloads"], 1);
    assert_eq!(from_16th["total_bytes"], MB);
}

#[tokio::test]
async fn stat_by_extension_groups_in_lower_case_largest_first() {
    let home = Home::seeded().await;
    let stats = home.json(&["stat", "--by-extension", "-o", "json"]);
    let rows = stats["by_extension"].as_array().unwrap();
    let seen: Vec<(&str, i64, i64)> = rows
        .iter()
        .map(|row| {
            (
                row["extension"].as_str().unwrap(),
                row["file_count"].as_i64().unwrap(),
                row["total_bytes"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [("mkv", 2, 30 * MB), ("mp4", 1, 30 * MB), ("srt", 1, MB)]
            .into_iter()
            .collect::<Vec<_>>()
            .as_slice()
    );
    let total: f64 = rows
        .iter()
        .map(|row| row["percentage"].as_f64().unwrap())
        .sum();
    assert!((total - 100.0).abs() < 0.01, "{total}");

    // Within a range, only that range's files
    let day = home.json(&[
        "stat",
        "--by-extension",
        "--since",
        "2025-01-15",
        "--until",
        "2025-01-15",
        "-o",
        "json",
    ]);
    assert_eq!(day["by_extension"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn both_commands_work_before_anything_was_downloaded() {
    let home = Home::empty();
    home.run(&["history"])
        .success()
        .stdout(predicate::str::contains("No history entries found"));
    assert!(home.names(&[]).is_empty());
    let stats = home.json(&["stat", "--by-extension", "-o", "json"]);
    assert_eq!(stats["total_downloads"], 0);
    assert_eq!(stats["total_bytes"], 0);
    assert_eq!(stats["average_speed"], 0.0);
    assert_eq!(stats["by_extension"].as_array().unwrap().len(), 0);
    home.run(&["stat"]).success();
}
