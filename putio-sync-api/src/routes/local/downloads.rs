//! Active download management routes (Task 4)
//!
//! Provides REST API endpoints for managing active downloads:
//! - POST /local/downloads        - Start new download
//! - GET  /local/downloads        - List active downloads
//! - GET  /local/downloads/:id    - Get download progress
//! - DELETE /local/downloads/:id  - Cancel download

use crate::error::ApiError;
use axum::{
    extract::{Path, State},
    routing::{delete, get, post},
    Json, Router,
};
use putio_sync_client::RemoteId;
use serde::{Deserialize, Serialize};

// Re-export AppState from parent
pub use crate::AppState;

/// Start download request
#[derive(Debug, Deserialize)]
pub struct StartDownloadRequest {
    pub file_id: RemoteId,
    pub filename: Option<String>,
    pub relative_path: Option<String>,
}

/// Download progress response
#[derive(Debug, Serialize)]
pub struct DownloadProgressResponse {
    pub id: RemoteId,
    pub file_id: RemoteId,
    pub filename: String,
    pub status: String,
    pub bytes_downloaded: u64,
    pub total_bytes: u64,
    pub speed_bps: f64,
    pub eta_seconds: Option<u64>,
    /// "downloading", or "checking" while a local file's checksum is read (feature 040)
    pub phase: &'static str,
}

/// Active downloads list response
#[derive(Debug, Serialize)]
pub struct ActiveDownloadsResponse {
    pub downloads: Vec<DownloadProgressResponse>,
    pub total: usize,
}

/// Success response with download ID
#[derive(Debug, Serialize)]
pub struct StartDownloadResponse {
    pub message: String,
    pub download_id: Option<RemoteId>,
}

/// Success response for cancellation
#[derive(Debug, Serialize)]
pub struct CancelResponse {
    pub message: String,
}

/// Create the downloads router
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", post(start_download))
        .route("/", get(list_downloads))
        .route("/:id", get(get_download_progress))
        .route("/:id", delete(cancel_download))
}

/// Start a new download
///
/// POST /local/downloads
///
/// Starts downloading a file immediately using the download manager.
async fn start_download(
    State(state): State<AppState>,
    Json(request): Json<StartDownloadRequest>,
) -> Result<Json<StartDownloadResponse>, ApiError> {
    // Validate file exists on Put.io
    let file_info = state
        .client
        .file(request.file_id)
        .await
        .map_err(ApiError::Client)?;
    let download_url = state
        .client
        .download_link(file_info.id.clone())
        .await
        .map_err(ApiError::Client)?;

    // Prepare download file
    let download_file = putio_sync_download::DownloadFile {
        file_id: file_info.id,
        filename: request.filename.unwrap_or(file_info.name.clone()),
        file_size: file_info.size as u64,
        download_url,
        relative_path: request.relative_path.unwrap_or_default(),
        crc32: file_info.crc32.clone(),
        save_as: None,
        fixed_path: false,
        overwrite: false,
    };

    // Start download in background
    let download_manager = state.download_manager.clone();
    let file_id = download_file.file_id.clone();
    let filename = download_file.filename.clone();

    tokio::spawn(async move {
        match download_manager.download_file(download_file, None).await {
            Ok(result) => {
                if result.success {
                    tracing::info!("API-initiated download completed: {}", filename);
                } else {
                    tracing::error!(
                        "API-initiated download failed: {} - {:?}",
                        filename,
                        result.error
                    );
                }
            }
            Err(e) => {
                tracing::error!("API-initiated download error: {} - {}", filename, e);
            }
        }
    });

    Ok(Json(StartDownloadResponse {
        message: format!("Download started for file: {}", file_info.name),
        download_id: Some(file_id),
    }))
}

/// List all active downloads
///
/// GET /local/downloads
///
/// Returns list of currently downloading files with progress information.
async fn list_downloads(
    State(state): State<AppState>,
) -> Result<Json<ActiveDownloadsResponse>, ApiError> {
    let active_downloads = state
        .download_manager
        .get_active_downloads()
        .await
        .map_err(|e| ApiError::InternalError(format!("Failed to get active downloads: {}", e)))?;

    let downloads: Vec<DownloadProgressResponse> = active_downloads
        .iter()
        .map(|d| DownloadProgressResponse {
            id: d.file_id.clone(),
            file_id: d.file_id.clone(),
            filename: d.filename.clone(),
            status: "downloading".to_string(),
            bytes_downloaded: d.bytes_downloaded,
            total_bytes: d.file_size,
            speed_bps: d.speed_bps,
            eta_seconds: d.eta_seconds,
            phase: d.phase,
        })
        .collect();

    Ok(Json(ActiveDownloadsResponse {
        total: downloads.len(),
        downloads,
    }))
}

/// Get progress for a specific download
///
/// GET /local/downloads/:id
///
/// Returns progress information for a specific download by file_id.
async fn get_download_progress(
    State(state): State<AppState>,
    Path(download_id): Path<RemoteId>,
) -> Result<Json<DownloadProgressResponse>, ApiError> {
    let progress = state
        .download_manager
        .get_download_progress(download_id.clone())
        .await
        .map_err(|e| ApiError::InternalError(format!("Failed to get download progress: {}", e)))?;

    match progress {
        Some(d) => Ok(Json(DownloadProgressResponse {
            id: d.file_id.clone(),
            file_id: d.file_id,
            filename: d.filename,
            status: "downloading".to_string(),
            bytes_downloaded: d.bytes_downloaded,
            total_bytes: d.file_size,
            speed_bps: d.speed_bps,
            eta_seconds: d.eta_seconds,
            phase: d.phase,
        })),
        None => Err(ApiError::NotFound(format!(
            "Download {} not found (not currently downloading)",
            download_id
        ))),
    }
}

/// Cancel an active download
///
/// DELETE /local/downloads/:id
///
/// Takes the file out of the queue and stops its download if it is running; the partial
/// file that download wrote is deleted (plan 70). The provider keeps its copy, and the
/// next sync may queue the file again. A download already past its last byte finishes.
/// An id that is not in the queue is 404.
async fn cancel_download(
    State(state): State<AppState>,
    Path(download_id): Path<RemoteId>,
) -> Result<Json<CancelResponse>, ApiError> {
    if let Some(db) = state.database.as_ref() {
        let queued = db
            .queue()
            .get_by_file_id(download_id.clone())
            .await
            .map_err(|e| ApiError::InternalError(format!("Failed to get queue item: {}", e)))?;
        if queued.is_none() {
            return Err(ApiError::NotFound(format!(
                "Download {} not found",
                download_id
            )));
        }
    }

    state
        .download_manager
        .cancel_download(download_id.clone())
        .await
        .map_err(|e| ApiError::InternalError(format!("Failed to cancel download: {}", e)))?;

    Ok(Json(CancelResponse {
        message: format!("Download {} cancelled successfully", download_id),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_router_creation() {
        let _router = router();
    }
}
