//! Library check routes (feature 063)
//!
//! - GET /library - The last comparison, from a doctor run or a refresh (`snapshot` is
//!   null before the first). Calls nothing.
//! - POST /library/refresh - List Put.io and compare again. Changes nothing.
//! - POST /library/fix - Apply one fix to the listed rows:
//!   `{"fix": "download", "items": ["not_downloaded:12"], "confirm": true}`
//!
//! A fix acts only on rows of the last comparison that offer it, and looks at each one
//! again first. `delete_putio` needs `"confirm": true`.

use crate::error::ApiError;
use axum::{
    extract::{rejection::JsonRejection, State},
    routing::{get, post},
    Json, Router,
};
use putio_sync_client::RemoteId;
use putio_sync_core::rules::Decision;
use putio_sync_db::Database;
use putio_sync_doctor::library::{self, Fix, Library, Local, Row, MAX_FIX_ITEMS};
use putio_sync_download::DownloadConfig;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use tracing::info;

pub use crate::AppState;

/// Create the library router
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(latest))
        .route("/refresh", post(refresh))
        .route("/fix", post(fix))
}

#[derive(Debug, Serialize)]
struct Latest {
    snapshot: Option<Arc<Library>>,
}

/// GET /library
async fn latest(State(state): State<AppState>) -> Json<Latest> {
    Json(Latest {
        snapshot: state.doctor.library(),
    })
}

/// POST /library/refresh. A request made during a refresh, or less than a minute after
/// one, gets the comparison there is.
async fn refresh(State(state): State<AppState>) -> Result<Json<Latest>, ApiError> {
    let snapshot = state
        .doctor
        .refresh_library()
        .await
        .map_err(ApiError::ServiceUnavailable)?;
    Ok(Json(Latest {
        snapshot: Some(snapshot),
    }))
}

#[derive(Debug, Deserialize)]
struct FixRequest {
    fix: String,
    #[serde(default)]
    items: Vec<String>,
    #[serde(default)]
    confirm: bool,
}

#[derive(Debug, Serialize)]
struct Skipped {
    key: String,
    reason: String,
}

#[derive(Debug, Serialize)]
struct FixOutcome {
    fix: Fix,
    done: Vec<String>,
    /// Rows that no longer need the fix, or that it is no longer safe for
    skipped: Vec<Skipped>,
    failed: Vec<Skipped>,
    snapshot: Option<Arc<Library>>,
}

/// What became of one row
enum Applied {
    Done,
    Skipped(&'static str),
    Failed(String),
}

const NOT_LISTED: &str = "No longer listed; refresh the comparison.";

/// POST /library/fix
async fn fix(
    State(state): State<AppState>,
    request: Result<Json<FixRequest>, JsonRejection>,
) -> Result<Json<FixOutcome>, ApiError> {
    let Json(request) = request.map_err(|rejection| ApiError::BadRequest(rejection.body_text()))?;
    let fix: Fix = request
        .fix
        .parse()
        .map_err(|_| ApiError::BadRequest(format!("unknown fix {:?}", request.fix)))?;
    if !fix.applies() {
        return Err(ApiError::BadRequest(format!(
            "{} is a link to the app; there is nothing to apply.",
            fix.as_str()
        )));
    }
    if request.items.is_empty() {
        return Err(ApiError::BadRequest("\"items\" is empty.".into()));
    }
    if request.items.len() > MAX_FIX_ITEMS {
        return Err(ApiError::BadRequest(format!(
            "At most {MAX_FIX_ITEMS} items in one request."
        )));
    }
    if fix.destructive() && !request.confirm {
        return Err(ApiError::BadRequest(format!(
            "{} deletes from Put.io and needs \"confirm\": true.",
            fix.as_str()
        )));
    }
    let db = state
        .database
        .clone()
        .ok_or_else(|| ApiError::ServiceUnavailable("Database unavailable".into()))?;
    let snapshot = state.doctor.library().ok_or_else(|| {
        ApiError::Conflict("No comparison yet; refresh the Library check first.".into())
    })?;

    let mut outcome = FixOutcome {
        fix,
        done: Vec::new(),
        skipped: Vec::new(),
        failed: Vec::new(),
        snapshot: None,
    };
    let mut seen = HashSet::new();
    // Rows that passed the look before a delete; deleted together in one Put.io call
    let mut to_delete: Vec<(String, RemoteId)> = Vec::new();
    for key in &request.items {
        if !seen.insert(key.as_str()) {
            continue;
        }
        let row = snapshot.row(key).filter(|row| row.fix == Some(fix));
        let (Some(row), Some(file_id)) = (row, row.and_then(|r| r.file_id.clone())) else {
            outcome.skipped.push(Skipped {
                key: key.clone(),
                reason: NOT_LISTED.into(),
            });
            continue;
        };
        let applied = match fix {
            Fix::Download => download(&state, &db, row, file_id).await,
            Fix::Requeue => requeue(&state, &db, row, file_id).await,
            Fix::DeletePutio => match may_delete(&db, row, file_id.clone()).await {
                Applied::Done => {
                    to_delete.push((key.clone(), file_id));
                    continue;
                }
                other => other,
            },
            Fix::OpenArr => Applied::Skipped(NOT_LISTED),
        };
        match applied {
            Applied::Done => outcome.done.push(key.clone()),
            Applied::Skipped(reason) => outcome.skipped.push(Skipped {
                key: key.clone(),
                reason: reason.into(),
            }),
            Applied::Failed(reason) => outcome.failed.push(Skipped {
                key: key.clone(),
                reason,
            }),
        }
    }
    if !to_delete.is_empty() {
        let ids: Vec<RemoteId> = to_delete.iter().map(|(_, id)| id.clone()).collect();
        // Checks each id's download row once more, then one delete call
        let deleted = state.download_manager.delete_remote(&ids).await;
        for (key, id) in to_delete {
            if deleted.deleted.contains(&id) {
                outcome.done.push(key);
            } else {
                outcome.failed.push(Skipped {
                    key,
                    reason: "Put.io did not delete it; see the logs.".into(),
                });
            }
        }
    }
    if matches!(fix, Fix::Download | Fix::Requeue) && !outcome.done.is_empty() {
        state.download_manager.wake_workers();
    }
    info!(
        fix = fix.as_str(),
        items = request.items.len(),
        done = outcome.done.len(),
        skipped = outcome.skipped.len(),
        failed = outcome.failed.len(),
        "Library fix applied"
    );
    // Rows dealt with leave the comparison; nothing is listed again
    let gone: HashSet<String> = outcome.done.iter().cloned().collect();
    state.doctor.library_forget(&gone);
    outcome.snapshot = state.doctor.library();
    Ok(Json(outcome))
}

/// Whether a queue row for the file is waiting or running
async fn active(db: &Database, file_id: impl Into<RemoteId>) -> Result<bool, String> {
    let file_id: RemoteId = file_id.into();
    match db.queue().get_by_file_id(file_id).await {
        Ok(row) => {
            Ok(row
                .is_some_and(|q| matches!(q.status.as_str(), "pending" | "downloading" | "paused")))
        }
        Err(e) => Err(e.to_string()),
    }
}

/// Queue a file never downloaded, with the filters a sync applies
async fn download(
    state: &AppState,
    db: &Database,
    row: &Row,
    file_id: impl Into<RemoteId>,
) -> Applied {
    let file_id: RemoteId = file_id.into();
    match active(db, file_id.clone()).await {
        Ok(true) => return Applied::Skipped("Already queued."),
        Ok(false) => {}
        Err(e) => return Applied::Failed(e),
    }
    // The rules may have changed since the comparison. A file they now refuse is left
    // alone: queueing it would apply them, and one of them may delete blocked files.
    let config = DownloadConfig::from(&state.config.read().await.download);
    let folder = library::folder_of(&row.path);
    if config.effective(&folder).decide(&row.name) != Decision::Download {
        return Applied::Skipped("A rule or filter now leaves it out.");
    }
    match state.download_manager.enqueue_tree(file_id).await {
        Ok(stats) if stats.files_downloaded > 0 => Applied::Done,
        Ok(_) => Applied::Skipped("Already queued or downloaded, or left out by a filter."),
        Err(e) => Applied::Failed(e.to_string()),
    }
}

/// Queue a failed row again, or a bad file to be downloaded over
async fn requeue(
    state: &AppState,
    db: &Database,
    row: &Row,
    file_id: impl Into<RemoteId>,
) -> Applied {
    let file_id: RemoteId = file_id.into();
    if row.reason == Some("queue_failed") {
        return match db.queue().retry_files(std::slice::from_ref(&file_id)).await {
            Ok(ids) if ids.contains(&(file_id)) => Applied::Done,
            Ok(_) => Applied::Skipped("No longer failed."),
            Err(e) => Applied::Failed(e.to_string()),
        };
    }
    match active(db, file_id.clone()).await {
        Ok(true) => return Applied::Skipped("Already queued."),
        Ok(false) => {}
        Err(e) => return Applied::Failed(e.to_string()),
    }
    let done = match db.downloads().find_by_file_id(file_id.clone()).await {
        Ok(Some(done)) if done.status == "completed" => done,
        Ok(_) => return Applied::Skipped("No longer recorded as downloaded."),
        Err(e) => return Applied::Failed(e.to_string()),
    };
    // Where it was saved, and under which name when that is not Put.io's
    let target = state.config.read().await.download.target_directory.clone();
    let local = Path::new(&done.local_path);
    let folder = library::local_folder(local, &target);
    let saved = local
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let save_as = (saved != putio_sync_core::rules::sanitize_name(&row.name)).then_some(saved);
    let kept = putio_sync_client::link_to_keep(state.client.as_ref(), file_id.clone());
    let link = match kept.await {
        Ok(link) => link,
        Err(e) => return Applied::Failed(e.to_string()),
    };
    match db
        .queue()
        .add_redownload(
            file_id,
            &row.name,
            row.size,
            &link,
            &folder,
            save_as.as_deref(),
        )
        .await
    {
        Ok(_) => Applied::Done,
        Err(e) => Applied::Failed(e.to_string()),
    }
}

/// Look again before a Put.io delete: the download is recorded as completed, nothing is
/// queued for the file, the pipeline does not hold its delete back, and the local file
/// is there with Put.io's size. `Done` means it may be deleted.
async fn may_delete(db: &Database, row: &Row, file_id: impl Into<RemoteId>) -> Applied {
    let file_id: RemoteId = file_id.into();
    match active(db, file_id.clone()).await {
        Ok(true) => return Applied::Skipped("A download of it is queued."),
        Ok(false) => {}
        Err(e) => return Applied::Failed(e),
    }
    let done = match db.downloads().find_by_file_id(file_id.clone()).await {
        Ok(Some(done)) if done.status == "completed" && done.file_size == row.size => done,
        Ok(_) => return Applied::Skipped("No longer recorded as downloaded."),
        Err(e) => return Applied::Failed(e.to_string()),
    };
    match db.deferred_deletes().list().await {
        Ok(held) if held.iter().any(|d| d.file_id == file_id) => {
            return Applied::Skipped("The pipeline deletes it when it is done.")
        }
        Ok(_) => {}
        Err(e) => return Applied::Failed(e.to_string()),
    }
    let size = u64::try_from(row.size).ok();
    match library::stat(Path::new(&done.local_path)) {
        Local::File(len) if Some(len) == size => Applied::Done,
        _ => Applied::Skipped("The local file is missing or not the same size."),
    }
}
