//! Web UI errors (feature 072): warn when the running version failed to load a script

use super::Ctx;
use crate::report::{Finding, Item, Status};
use chrono::{Duration, Utc};
use putio_sync_core::msg;
use putio_sync_core::usage_stats::{self, Answer};
use putio_sync_db::UsageKey;

/// Days of counts the check looks at
const WINDOW_DAYS: i64 = 7;

/// The version the web UI reports and the server stores under
const VERSION: &str = env!("CARGO_PKG_VERSION");

pub(crate) async fn ui_errors(ctx: &Ctx) -> Finding {
    let Some(db) = &ctx.db else {
        return Finding::skipped(msg!("Skipped: there is no database."));
    };
    if usage_stats::answer(&ctx.config.usage_stats) != Answer::Yes {
        return Finding::skipped(msg!("Usage and error reports are off."));
    }
    let since = (Utc::now() - Duration::days(WINDOW_DAYS))
        .format("%Y-%m-%d")
        .to_string();
    match db.ui_usage().totals_since(&since).await {
        Ok(rows) => finding(&rows, VERSION),
        Err(e) => Finding::new(
            Status::Warning,
            msg!("Could not read the web UI error counts: {0}", e.to_string()),
        ),
    }
}

fn is_error(kind: &str) -> bool {
    matches!(kind, "load" | "uncaught" | "rejection" | "api")
}

fn place(key: &UsageKey) -> String {
    if key.file.is_empty() {
        key.name.clone()
    } else {
        format!("{}:{}", key.file, key.line)
    }
}

pub(crate) fn finding(rows: &[(UsageKey, u64)], version: &str) -> Finding {
    let mine = || {
        rows.iter()
            .filter(|(k, n)| *n > 0 && k.version == version && is_error(&k.kind))
    };
    let loads: Vec<_> = mine().filter(|(k, _)| k.kind == "load").collect();
    let others: Vec<_> = mine().filter(|(k, _)| k.kind != "load").collect();
    let other_items = others.iter().map(|(k, n)| {
        Item::new(
            format!("{}:{}", k.kind, place(k)),
            format!("{} · {}", k.kind, place(k)),
        )
        .detail(format!("{n} time(s)"))
    });

    if loads.is_empty() {
        let items: Vec<Item> = other_items.collect();
        let summary = if items.is_empty() {
            msg!("No web UI errors in the last {0} days.", WINDOW_DAYS)
        } else {
            msg!(
                "The web UI reported other errors in the last {0} days; none was a script that failed to load.",
                WINDOW_DAYS
            )
        };
        return Finding::ok(summary).items(items);
    }

    let total: u64 = loads.iter().map(|(_, n)| n).sum();
    let mut items: Vec<Item> = loads
        .iter()
        .map(|(k, n)| Item::new(place(k), place(k)).detail(format!("{n} time(s)")))
        .collect();
    items.extend(other_items);
    Finding::new(
        Status::Warning,
        msg!(
            "The web UI failed to load a script {0} time(s) in the last {1} days.",
            total,
            WINDOW_DAYS
        ),
    )
    .suggest(msg!(
        "Reload the page. If it keeps happening, report it on GitHub with the file and line below."
    ))
    .items(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(kind: &str, file: &str, line: u32, version: &str, n: u64) -> (UsageKey, u64) {
        (
            UsageKey {
                kind: kind.into(),
                name: "script".into(),
                file: file.into(),
                line,
                version: version.into(),
            },
            n,
        )
    }

    #[test]
    fn load_error_on_running_version_warns() {
        let f = finding(&[row("load", "provider.js", 42, "1.0.0", 3)], "1.0.0");
        assert_eq!(f.status, Status::Warning);
        assert!(f
            .items
            .iter()
            .any(|i| { i.label.contains("provider.js:42") }));
        assert!(f.summary.contains('3'), "{}", f.summary);
    }

    #[test]
    fn old_version_load_error_is_ignored() {
        let f = finding(&[row("load", "provider.js", 42, "0.9.0", 3)], "1.0.0");
        assert_eq!(f.status, Status::Ok);
        assert!(f.items.is_empty());
    }

    #[test]
    fn other_kinds_are_listed_not_warned() {
        let f = finding(
            &[
                row("uncaught", "app.js", 7, "1.0.0", 2),
                row("page", "", 0, "1.0.0", 9),
            ],
            "1.0.0",
        );
        assert_eq!(f.status, Status::Ok);
        assert_eq!(f.items.len(), 1);
        assert!(f.items[0].label.contains("app.js:7"));
    }
}
