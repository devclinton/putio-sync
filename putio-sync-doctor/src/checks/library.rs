//! The Library check (feature 063): what Put.io, the disk and Radarr/Sonarr disagree on.
//! It reads the run's shared listing, so it adds no Put.io call of its own, and leaves
//! its snapshot for the Library check page.

use super::Ctx;
use crate::library::{self, Kind, Library};
use crate::report::{Finding, Item, Status};
use putio_sync_core::msg;
use std::sync::Arc;

/// Rows listed as items at most
const ITEMS: usize = 20;

pub(crate) async fn library(ctx: &Ctx) -> Finding {
    if ctx.db.is_none() {
        return Finding::skipped(msg!("Needs the database."));
    }
    let walk = ctx.walk().await;
    let snapshot = match library::build(ctx, walk).await {
        Ok(snapshot) => Arc::new(snapshot),
        Err(e) => return Finding::skipped(msg!("Could not compare the library: {0}", e)),
    };
    *ctx.library.write().unwrap_or_else(|e| e.into_inner()) = Some(snapshot.clone());
    finding(&snapshot)
}

/// Grade a snapshot. Only what has a fix in putio-sync makes it a warning.
pub(crate) fn finding(snapshot: &Library) -> Finding {
    let counts = &snapshot.counts;
    if counts.total() == 0 {
        return Finding::ok(if snapshot.complete {
            msg!(
                "Put.io, the download folder and Radarr/Sonarr agree on {0} files.",
                snapshot.files
            )
        } else {
            msg!(
                "Put.io, the download folder and Radarr/Sonarr agree on {0} files. Put.io could not be listed in full, so files gone from Put.io are not reported.",
                snapshot.files
            )
        });
    }
    let broken = counts.incomplete + counts.failed_check;
    let summary = if snapshot.complete {
        msg!(
            "{0} on Put.io not downloaded, {1} incomplete or failing a check, {2} left on Put.io, {3} gone from Put.io, {4} waiting for Radarr/Sonarr.",
            counts.not_downloaded,
            broken,
            counts.left_on_putio,
            counts.gone_from_putio,
            counts.arr_waiting
        )
    } else {
        msg!(
            "{0} on Put.io not downloaded, {1} incomplete or failing a check, {2} left on Put.io, {3} waiting for Radarr/Sonarr. Put.io could not be listed in full, so files gone from Put.io are not reported.",
            counts.not_downloaded,
            broken,
            counts.left_on_putio,
            counts.arr_waiting
        )
    };
    let status = if counts.warnings() > 0 {
        Status::Warning
    } else {
        Status::Ok
    };
    let items = snapshot
        .rows
        .iter()
        .filter(|row| counts.warnings() == 0 || row.kind.warns())
        .take(ITEMS)
        .map(|row| Item::new(&row.key, &row.path).detail(label(row.kind)))
        .collect();
    Finding::new(status, summary)
        .suggest(msg!(
            "Open Library check in the web UI (#/library), or run putio-sync doctor --library, to see each one and its fix."
        ))
        .items(items)
}

/// A kind in a few words, for the report's item list
fn label(kind: Kind) -> &'static str {
    match kind {
        Kind::NotDownloaded => "not downloaded",
        Kind::Incomplete => "incomplete",
        Kind::FailedCheck => "failed its check",
        Kind::LeftOnPutio => "left on Put.io",
        Kind::GoneFromPutio => "gone from Put.io",
        Kind::ArrWaiting => "waiting for Radarr/Sonarr",
    }
}
