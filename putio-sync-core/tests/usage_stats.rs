//! Anonymous usage stats (feature 058, part 2): what the payload holds, and when anything is sent

use chrono::{DateTime, Duration as Span, Utc};
use putio_sync_core::config::{ArrKind, ArrServer, AuthConfig, Config};
use putio_sync_core::hooks::{HookConfig, HookStage};
use putio_sync_core::net_guard::Reach;
use putio_sync_core::plugins::PluginSettings;
use putio_sync_core::usage_stats::{
    self as stats, Answer, Inputs, Schedule, SendError, UsageStatsConfig,
};
use std::time::Duration;

fn hook(name: &str, stage: Option<HookStage>) -> HookConfig {
    toml::from_str::<HookConfig>(&format!(
        "name = \"{name}\"\nurl = \"https://hooks.bobs-nas.lan/secret-path\"\nevents = [\"*\"]\n{}",
        stage.map_or(String::new(), |s| format!("stage = \"{}\"\n", s.as_str()))
    ))
    .unwrap()
}

fn plugin(name: &str, enabled: bool) -> PluginSettings {
    PluginSettings {
        name: name.into(),
        enabled,
        approved_hosts: vec!["nas.bobs-house.lan".into()],
        approved_paths: vec!["r:/home/bob/private".into()],
        ..PluginSettings::default()
    }
}

/// A config full of values that must never leave the machine
#[allow(clippy::field_reassign_with_default)]
fn sensitive() -> Config {
    let mut c = Config::default();
    c.auth = Some(AuthConfig::with_token("TOKEN-SECRET-123".into()));
    c.api.auth_token = Some("API-TOKEN-SECRET".into());
    c.download.target_directory = "/home/bob/Downloads/secret-movies".into();
    c.sync.local_path = "/mnt/bobs-nas/sync".into();
    c.watch.enabled = true;
    c.watch.paths = vec!["/mnt/bobs-nas/watch-folder".into()];
    c.dlna.enabled = true;
    c.dlna.name = "Bob's Living Room".into();
    c.tailscale.allowed_users = vec!["bob@example.com".into()];
    c.tailscale.identity_sign_in = true;
    c.arr.enabled = true;
    c.arr.servers = vec![ArrServer {
        kind: ArrKind::Sonarr,
        name: Some("Bobs Sonarr".into()),
        url: "http://sonarr.bobs-house.lan:8989".into(),
        api_key: Some("ARR-KEY-SECRET".into()),
        category: None,
    }];
    c.hooks = vec![
        hook("bobs-private-hook", None),
        hook("bobs-stage-hook", Some(HookStage::PostProcessing)),
    ];
    c.plugins = vec![
        plugin("bobs-private-plugin", true),
        plugin("ntfy", true),
        plugin("plex", false),
    ];
    c.usage_stats.enabled = Some(true);
    c.usage_stats.endpoint = Some("https://stats.example/ingest".into());
    c
}

fn inputs() -> Inputs {
    Inputs {
        build: "snap".into(),
        downloads_7d: 30,
        library_bytes: 2_000_000_000_000,
        crash_reports: true,
        ui: Default::default(),
    }
}

#[test]
fn the_payload_has_flags_and_buckets_and_nothing_personal() {
    let id = "11111111-2222-4333-8444-555555555555";
    let p = stats::payload(&sensitive(), &inputs(), id);
    let json = serde_json::to_string_pretty(&p).unwrap();

    for secret in [
        "bob",
        "Bob",
        "secret",
        "SECRET",
        "TOKEN",
        "/home",
        "/mnt",
        ".lan",
        "example.com",
        "stats.example",
        "8989",
        "hooks.",
        "Living Room",
    ] {
        assert!(!json.contains(secret), "{secret:?} in {json}");
    }

    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["schema"], 2);
    assert_eq!(v["install_id"], id);
    assert_eq!(v["build"], "snap");
    assert!(
        ["linux", "macos", "windows", "freebsd", "netbsd", "openbsd", "other"]
            .contains(&v["os"].as_str().unwrap())
    );
    assert!(v["arch"].is_string());
    let f = &v["features"];
    assert_eq!(f["arr"], true);
    assert_eq!(f["watch_folders"], true);
    assert_eq!(f["dlna"], true);
    assert_eq!(f["tailscale"], true);
    assert_eq!(f["metrics"], sensitive().metrics.enabled);
    assert_eq!(f["subtitles"], false);
    assert_eq!(f["crash_reports"], true);
    assert_eq!(f["event_hooks"], true);
    assert_eq!(f["pipeline_stages"]["post_processing"], true);
    assert_eq!(f["pipeline_stages"]["pre_download"], false);
    // Only the bundled plugin that is on, by name
    assert_eq!(f["plugins"], serde_json::json!(["ntfy"]));
    assert_eq!(v["sizes"]["files_per_day"], "1-10");
    assert_eq!(v["sizes"]["library"], "1-10TB");
    // No keys beyond these
    let mut keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "arch",
            "build",
            "features",
            "install_id",
            "os",
            "schema",
            "sizes",
            "ui",
            "version"
        ]
    );
}

fn at(h: i64) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-03-01T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc)
        + Span::hours(h)
}

fn config_for(endpoint: &str, enabled: bool) -> Config {
    let mut c = sensitive();
    c.usage_stats.enabled = Some(enabled);
    c.usage_stats.endpoint = Some(endpoint.into());
    c
}

#[tokio::test]
async fn off_or_without_an_endpoint_sends_nothing() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", mockito::Matcher::Any)
        .expect(0)
        .create_async()
        .await;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(stats::FILE_NAME);

    let off = config_for(&server.url(), false);
    assert_eq!(
        stats::send_now(&file, &off, &inputs(), at(0), Reach::Local).await,
        Err(SendError::NotActive)
    );
    let no_endpoint = config_for("", true);
    assert_eq!(
        stats::send_now(&file, &no_endpoint, &inputs(), at(0), Reach::Local).await,
        Err(SendError::NotActive)
    );
    // The schedule never asks for a send either, however long it waits
    let mut s = Schedule::new(Duration::ZERO);
    for cfg in [&off, &no_endpoint] {
        for h in [0, 24, 1000] {
            assert!(!s.due(&cfg.usage_stats, None, at(h)));
        }
    }
    mock.assert_async().await;
    assert!(!file.exists(), "nothing is written while off");
}

#[tokio::test]
async fn a_send_posts_the_payload_once_and_records_the_time() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/ingest")
        .match_header("content-type", "application/json")
        .match_header(
            "user-agent",
            concat!("putio-sync/", env!("CARGO_PKG_VERSION")),
        )
        .match_body(mockito::Matcher::PartialJson(serde_json::json!({
            "schema": 2,
            "build": "snap",
        })))
        .with_status(204)
        .expect(1)
        .create_async()
        .await;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(stats::FILE_NAME);
    let config = config_for(&format!("{}/ingest", server.url()), true);

    stats::send_now(&file, &config, &inputs(), at(0), Reach::Local)
        .await
        .unwrap();
    mock.assert_async().await;
    let state = stats::load(&file);
    assert_eq!(state.sent_at(), Some(at(0)));
    assert_eq!(state.attempted_at(), Some(at(0)));
}

#[tokio::test]
async fn a_local_endpoint_is_refused_unless_local_is_allowed() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", mockito::Matcher::Any)
        .expect(0)
        .create_async()
        .await;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(stats::FILE_NAME);
    let config = config_for(&server.url(), true);
    let err = stats::send_now(&file, &config, &inputs(), at(0), Reach::Public)
        .await
        .unwrap_err();
    assert!(
        matches!(&err, SendError::Failed(e) if e.contains("not allowed")),
        "{err:?}"
    );
    mock.assert_async().await;
    // The failed attempt counts: the next try is tomorrow
    let state = stats::load(&file);
    assert_eq!(state.attempted_at(), Some(at(0)));
    assert_eq!(state.sent_at(), None);
}

#[tokio::test]
async fn a_failing_receiver_is_tried_once_a_day_at_most() {
    let mut server = mockito::Server::new_async().await;
    let mock = server
        .mock("POST", "/")
        .with_status(500)
        .expect(3)
        .create_async()
        .await;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(stats::FILE_NAME);
    let config = config_for(&format!("{}/", server.url()), true);

    // Drive the schedule with an injected clock, one tick an hour, for three and a bit days
    let mut schedule = Schedule::new(Duration::from_secs(1800));
    let mut sends = Vec::new();
    for hour in 0..=75 {
        let now = at(hour) + Span::minutes(1);
        let last = stats::load(&file).attempted_at();
        if schedule.due(&config.usage_stats, last, now) {
            let r = stats::send_now(&file, &config, &inputs(), now, Reach::Local).await;
            assert!(matches!(r, Err(SendError::Failed(_))));
            sends.push(hour);
            schedule = Schedule::new(Duration::from_secs(1800));
        }
    }
    // First after the delay, then a day (plus the delay) apart
    assert_eq!(sends, vec![1, 26, 51]);
    mock.assert_async().await;
}

#[test]
fn an_unwritable_state_file_stops_a_send_before_it_starts() {
    let dir = tempfile::tempdir().unwrap();
    // A directory where the file should be
    let file = dir.path().join(stats::FILE_NAME);
    std::fs::create_dir(&file).unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let config = config_for("https://stats.example/", true);
    let r = rt.block_on(stats::send_now(
        &file,
        &config,
        &inputs(),
        at(0),
        Reach::Public,
    ));
    assert!(matches!(r, Err(SendError::NotSaved(_))), "{r:?}");
}

#[test]
fn the_config_round_trips_and_defaults_stay_out_of_a_saved_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    Config::default().save(&path).unwrap();
    assert!(!std::fs::read_to_string(&path)
        .unwrap()
        .contains("usage_stats"));
    let mut c = Config::default();
    c.usage_stats.enabled = Some(true);
    c.usage_stats.endpoint = Some("https://stats.example/ingest".into());
    c.save(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("[usage_stats]"), "{text}");
    let back: Config = toml::from_str(&text).unwrap();
    assert_eq!(back.usage_stats, c.usage_stats);
    c.usage_stats.endpoint = Some("ftp://x".into());
    assert!(c.validate().is_err());
}

fn parse(text: &str) -> Config {
    toml::from_str(text).unwrap()
}

#[test]
fn no_key_is_unanswered() {
    let c = UsageStatsConfig::default();
    assert_eq!(stats::answer(&c), Answer::Unanswered);
    assert!(!stats::recording(&c));
}

#[test]
fn answered_no_survives_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let mut c = Config::default();
    c.usage_stats.enabled = Some(false);
    c.save(&path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("[usage_stats]"), "{text}");
    assert!(text.contains("enabled = false"), "{text}");
    assert_eq!(stats::answer(&parse(&text).usage_stats), Answer::No);
}

#[test]
fn upgrade_from_058_on_keeps_endpoint() {
    let c = parse("[usage_stats]\nenabled = true\nendpoint = \"https://stats.example/\"\n");
    assert_eq!(stats::answer(&c.usage_stats), Answer::Yes);
    assert_eq!(stats::endpoint(&c.usage_stats), "https://stats.example/");
}

#[test]
fn empty_endpoint_records_but_does_not_send() {
    let c = UsageStatsConfig {
        enabled: Some(true),
        endpoint: Some(String::new()),
    };
    assert!(stats::recording(&c));
    assert!(!stats::sending(&c));
}

#[test]
fn answer_serializes_lowercase() {
    let json = |a: Answer| serde_json::to_string(&a).unwrap();
    assert_eq!(json(Answer::Unanswered), "\"unanswered\"");
    assert_eq!(json(Answer::Yes), "\"yes\"");
    assert_eq!(json(Answer::No), "\"no\"");
}

fn ek(kind: &str, line: u32) -> stats::ErrorKey {
    stats::ErrorKey {
        kind: kind.into(),
        name: "TypeError".into(),
        file: "pages/status.js".into(),
        line,
    }
}

#[test]
fn payload_v2_has_every_listed_name() {
    use putio_sync_core::ui_events::{FEATURES, PAGES, SECTIONS};
    let p = stats::payload(&Config::default(), &Inputs::default(), "id");
    assert_eq!(p.ui.pages.len(), PAGES.len());
    assert_eq!(p.ui.sections.len(), SECTIONS.len());
    assert_eq!(p.ui.features.len(), FEATURES.len());
    for m in [&p.ui.pages, &p.ui.sections, &p.ui.features] {
        assert!(m.values().all(|v| v == "0"));
    }
    assert!(p.ui.errors.is_empty());
}

#[test]
fn payload_usage_is_bucketed_and_unknown_names_dropped() {
    let mut i = Inputs::default();
    i.ui.usage = vec![
        ("page".into(), "settings".into(), 3),
        ("page".into(), "status".into(), 9),
        ("page".into(), "not-a-page".into(), 4),
        ("feature".into(), "tour_start".into(), 1),
    ];
    let p = stats::payload(&Config::default(), &i, "id");
    assert_eq!(p.ui.pages["settings"], "1-5");
    assert_eq!(p.ui.pages["status"], "6+");
    assert!(!p.ui.pages.contains_key("not-a-page"));
    assert_eq!(p.ui.features["tour_start"], "1-5");
}

#[test]
fn payload_errors_capped_and_bucketed() {
    let mut i = Inputs::default();
    i.ui.errors = (0..25).map(|n| (ek("uncaught", n), 1)).collect();
    i.ui.errors.push((ek("load", 99), 11));
    let p = stats::payload(&Config::default(), &i, "id");
    assert_eq!(p.ui.errors.len(), 20);
    assert_eq!(p.ui.errors[0].count, "11+");
    assert_eq!(p.ui.errors[0].kind, "load");
    assert_eq!(p.ui.errors[1].count, "1");
    // Ties sort by kind, file, line
    assert_eq!(p.ui.errors[1].line, 0);
    assert_eq!(p.ui.errors[2].line, 1);
}

fn row(kind: &str, name: &str, file: &str, line: u32, version: &str, count: u64) -> stats::UiRow {
    stats::UiRow {
        kind: kind.into(),
        name: name.into(),
        file: file.into(),
        line,
        version: version.into(),
        count,
    }
}

#[test]
fn payload_has_no_message() {
    // Rows go through the same mapping the API and CLI use. Free text in any field that
    // could carry it (name, file, kind, or a usage name) must not reach the payload.
    let secret = "SECRETMARK";
    let rows = vec![
        row(
            "uncaught",
            &format!("TypeError: {secret} at /home/bob"),
            "pages/status.js",
            7,
            "1.0.0",
            3,
        ),
        row(
            "load",
            "SyntaxError",
            &format!("{secret}/../x.js"),
            8,
            "1.0.0",
            2,
        ),
        row("api", &format!("{secret}-route"), "api.js", 500, "1.0.0", 1),
        row(secret, "TypeError", "api.js", 1, "1.0.0", 1),
        row("page", secret, "", 0, "1.0.0", 4),
        row("uncaught", "Error", "app.js", 1, "0.0.1", 9),
    ];
    let counts = stats::UiCounts::from_rows(rows, "1.0.0");
    // Old-version row dropped, unknown kind dropped, names and files fall back to `other`
    assert_eq!(counts.errors.len(), 3);
    assert!(counts
        .errors
        .iter()
        .all(|(k, _)| k.name == "other" || k.name == "SyntaxError"));
    let i = Inputs {
        ui: counts,
        ..Default::default()
    };
    let json = serde_json::to_string(&stats::payload(&Config::default(), &i, "id")).unwrap();
    assert!(!json.contains(secret), "{json}");
    assert!(!json.contains("/home"), "{json}");
    assert!(json.contains("\"file\":\"pages/status.js\""));
    assert!(json.contains("\"count\":\"2-10\""));
    assert!(!json.contains("0.0.1"));
}

#[test]
fn shipped_files_are_one_directory_deep_at_most() {
    let f = |file: &str| {
        stats::UiCounts::from_rows(vec![row("load", "Error", file, 1, "v", 1)], "v").errors[0]
            .0
            .file
            .clone()
    };
    assert_eq!(f("pages/status.js"), "pages/status.js");
    assert_eq!(f("api.js"), "api.js");
    assert_eq!(f("a/b/c.js"), "other");
    assert_eq!(f("../x.js"), "other");
    assert_eq!(f("Status.js"), "other");
    assert_eq!(f(""), "other");
}

#[test]
fn window_start_is_six_days_back_utc() {
    let now = DateTime::parse_from_rfc3339("2026-12-07T01:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    assert_eq!(stats::ui_window_start(now), "2026-12-01");
}
