//! Event checking for UI reports (feature 072).
use putio_sync_core::ui_events::{check, error_count_bucket, usage_bucket, UiEvent};
use serde_json::json;

#[test]
fn pages_and_features_pass() {
    assert_eq!(
        check(&json!({"type":"page","name":"settings"}), &[]),
        Some(UiEvent::Page("settings".into()))
    );
    assert_eq!(
        check(&json!({"type":"feature","name":"palette_open"}), &[]),
        Some(UiEvent::Feature("palette_open".into()))
    );
    assert_eq!(
        check(&json!({"type":"section","name":"network"}), &[]),
        Some(UiEvent::Section("network".into()))
    );
}

#[test]
fn unknown_names_are_dropped() {
    assert_eq!(check(&json!({"type":"page","name":"login"}), &[]), None);
    assert_eq!(
        check(&json!({"type":"page","name":"settings?x=1"}), &[]),
        None
    );
    assert_eq!(check(&json!({"type":"section","name":"secret"}), &[]), None);
    assert_eq!(check(&json!({"type":"click","name":"settings"}), &[]), None);
}

#[test]
fn error_fields_are_normalised() {
    let raw = json!({"type":"error","kind":"load","name":"WeirdError","file":"evil.js","line":42,"message":"x".repeat(900)});
    let Some(UiEvent::Error(sig)) = check(&raw, &["provider.js"]) else {
        panic!("expected an error event");
    };
    assert_eq!(sig.kind, "load");
    assert_eq!(sig.name, "other");
    assert_eq!(sig.file, "other");
    assert_eq!(sig.line, 42);
    assert_eq!(sig.message.unwrap().chars().count(), 500);

    let raw =
        json!({"type":"error","kind":"uncaught","name":"TypeError","file":"provider.js","line":7});
    let Some(UiEvent::Error(sig)) = check(&raw, &["provider.js"]) else {
        panic!()
    };
    assert_eq!(
        (sig.name.as_str(), sig.file.as_str()),
        ("TypeError", "provider.js")
    );
    assert_eq!(sig.message, None);
}

#[test]
fn error_rejects_bad_kind_and_huge_line() {
    let bad_kind = json!({"type":"error","kind":"zzz","name":"Error","file":"a.js","line":1});
    assert_eq!(check(&bad_kind, &["a.js"]), None);
    let huge = json!({"type":"error","kind":"load","name":"Error","file":"a.js","line":1_000_001});
    assert_eq!(check(&huge, &["a.js"]), None);
}

#[test]
fn api_errors_keep_5xx_and_network_only() {
    let mk =
        |s: u32| json!({"type":"error","kind":"api","name":"settings","file":"api.js","line":s});
    assert_eq!(check(&mk(404), &[]), None);
    assert!(check(&mk(502), &[]).is_some());
    assert!(check(&mk(0), &[]).is_some());
    let unknown = json!({"type":"error","kind":"api","name":"nope","file":"api.js","line":500});
    let Some(UiEvent::Error(sig)) = check(&unknown, &[]) else {
        panic!()
    };
    assert_eq!(sig.name, "other");
    assert_eq!(sig.file, "api.js");
    assert_eq!(sig.line, 500);
}

#[test]
fn bucket_edges() {
    assert_eq!([0, 1, 5, 6].map(usage_bucket), ["0", "1-5", "1-5", "6+"]);
    assert_eq!(
        [1, 2, 10, 11].map(error_count_bucket),
        ["1", "2-10", "2-10", "11+"]
    );
}
