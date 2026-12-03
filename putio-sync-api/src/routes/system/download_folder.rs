//! The download folder guard (feature 073)
//!
//! - POST /download-folder/check   - Probe the folder now (**Check now**); the
//!   `download_folder` object of `GET /status`
//! - POST /download-folder/confirm - Write `.putio-sync-folder` into the configured folder,
//!   or into `{path}` when Settings confirms a folder about to be saved, then probe.
//!   `404 folder_missing` when the folder does not exist (it is never created), `409
//!   not_writable` when the marker can't be written, `400` for a relative `path`.

use crate::error::ApiError;
use crate::AppState;
use axum::{extract::State, routing::post, Json, Router};
use chrono::SecondsFormat;
use putio_sync_core::download_folder::FolderReason;
use putio_sync_download::gates::FolderState;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/check", post(check))
        .route("/confirm", post(confirm))
}

/// The `download_folder` object: `reason` and `since` only while held
#[derive(Debug, Serialize, PartialEq)]
pub struct DownloadFolderView {
    /// `available` or `held`
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<FolderReason>,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
}

impl DownloadFolderView {
    pub fn new(folder: FolderState, path: &Path) -> Self {
        Self {
            state: if folder.reason.is_some() {
                "held"
            } else {
                "available"
            },
            reason: folder.reason,
            path: path.display().to_string(),
            since: folder
                .reason
                .and(folder.since)
                .map(|t| t.to_rfc3339_opts(SecondsFormat::Secs, true)),
        }
    }

    /// The state as it stands, without probing
    pub fn of(state: &AppState) -> Self {
        let manager = &state.download_manager;
        Self::new(manager.download_folder(), &manager.download_folder_path())
    }
}

/// POST /download-folder/check
async fn check(State(state): State<AppState>) -> Json<DownloadFolderView> {
    let manager = &state.download_manager;
    let folder = manager.recheck_folder().await;
    Json(DownloadFolderView::new(
        folder,
        &manager.download_folder_path(),
    ))
}

#[derive(Debug, Default, Deserialize)]
pub struct ConfirmBody {
    pub path: Option<PathBuf>,
}

/// POST /download-folder/confirm
async fn confirm(
    State(state): State<AppState>,
    body: Option<Json<ConfirmBody>>,
) -> Result<Json<DownloadFolderView>, ApiError> {
    let body = body.map(|Json(b)| b).unwrap_or_default();
    let dir = match body.path {
        Some(path) if !path.is_absolute() => {
            return Err(ApiError::BadRequest(
                "path must be an absolute folder path".to_string(),
            ))
        }
        Some(path) => path,
        None => state.download_manager.download_folder_path(),
    };
    if !dir.is_dir() {
        return Err(ApiError::NotFound("folder_missing".to_string()));
    }
    if let Err(e) = putio_sync_core::setup::write_folder_marker(&dir) {
        tracing::warn!(
            "Could not mark {} as the download folder: {e}",
            dir.display()
        );
        return Err(ApiError::Conflict("not_writable".to_string()));
    }
    tracing::info!("Marked {} as the download folder", dir.display());
    Ok(check(State(state)).await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    #[test]
    fn reason_and_since_only_while_held() {
        let since = Utc.with_ymd_and_hms(2026, 12, 2, 9, 14, 3).unwrap();
        let held = FolderState {
            reason: Some(FolderReason::Missing),
            since: Some(since),
            probed: true,
        };
        let json =
            serde_json::to_value(DownloadFolderView::new(held, Path::new("/downloads"))).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "state": "held",
                "reason": "missing",
                "path": "/downloads",
                "since": "2026-12-02T09:14:03Z"
            })
        );
        let ok = FolderState {
            reason: None,
            since: Some(since),
            probed: true,
        };
        let json =
            serde_json::to_value(DownloadFolderView::new(ok, Path::new("/downloads"))).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"state": "available", "path": "/downloads"})
        );
    }
}
