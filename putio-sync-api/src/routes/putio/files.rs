//! Put.io file proxy routes
//!
//! Provides REST API endpoints for Put.io file operations:
//! - GET  /putio/files           - List files for folder (supports sorting)
//! - GET  /putio/files/search?q= - Find files by name (feature 061)
//! - GET  /putio/files/:id       - Get file details
//! - DELETE /putio/files/:id     - Delete file/folder (recursive optional)
//! - POST /putio/files/delete    - Delete several files/folders with one Put.io call
//! - GET  /putio/files/:id/download - Get download URL

use crate::error::ApiError;
use crate::handlers::{files, unique_ids};
use crate::models::files::{DeleteFilesRequest, FileResponse, ListFilesRequest, SearchQuery};
use crate::models::{ListResponse, SuccessResponse};
use axum::{
    extract::{rejection::JsonRejection, Path, Query, State},
    routing::{delete, get, post},
    Json, Router,
};
use putio_sync_client::Feature;
use putio_sync_client::RemoteId;

// Re-export AppState from parent
pub use crate::AppState;

/// Queue states that still need the file on Put.io
const QUEUED: [&str; 3] = ["pending", "downloading", "paused"];

/// Create the Put.io files router
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_files))
        .route("/delete", post(delete_many))
        .route("/search", get(search))
        .route("/:id", get(get_file))
        .route("/:id", delete(delete_file))
        .route("/:id/download", get(get_download_url))
}

/// List files in a folder
///
/// GET /putio/files?parent_id=0&recursive=false&sort=name
async fn list_files(
    State(state): State<AppState>,
    Query(request): Query<ListFilesRequest>,
) -> Result<Json<ListResponse<FileResponse>>, ApiError> {
    files::list_files(&state.client, request).await.map(Json)
}

/// Results the command palette asks put.io for
const SEARCH_LIMIT: u32 = 50;

/// One put.io match for the command palette
#[derive(Debug, serde::Serialize)]
struct PutioHit {
    id: RemoteId,
    name: String,
    parent_id: RemoteId,
    is_folder: bool,
    size: u64,
}

/// Find files by name with put.io's search (feature 061)
///
/// GET /putio/files/search?q=<text> → `{ files: [{ id, name, parent_id, is_folder, size }] }`
async fn search(
    State(state): State<AppState>,
    Query(query): Query<SearchQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // Refused before the query is read when no provider in use can search. Put.io
    // searches itself; Real-Debrid's torrent and file names are filtered (071, FR-016),
    // and with several providers every one that can search is asked.
    let client = &*state.client;
    let searches = putio_sync_client::each(client)
        .iter()
        .any(|m| m.capabilities().has(Feature::Search));
    if !searches {
        putio_sync_client::require(client, Feature::Search)?;
    }
    let q = query.text()?;
    let found = client.search(q, SEARCH_LIMIT).await.map_err(|e| {
        // A provider that says it searches but has no search written is a 501, not a 502
        if let putio_sync_client::ClientError::NotAvailable { .. } = e {
            return ApiError::from(e);
        }
        // With several providers every one failed (one alone is left out), so no one
        // provider is named
        let label = match client.members() {
            Some(_) => "File",
            None => putio_sync_client::provider_info(client.name())
                .map(|info| info.label)
                .unwrap_or("The provider's"),
        };
        tracing::warn!(error = %e, "file search failed");
        ApiError::BadGateway(format!("{label} search failed")).with_details(e.to_string())
    })?;
    tracing::debug!(hits = found.len(), "file search");
    let files: Vec<PutioHit> = found
        .into_iter()
        .map(|f| PutioHit {
            id: f.id,
            parent_id: f.parent_id.unwrap_or_default(),
            is_folder: f.is_folder,
            size: u64::try_from(f.size).unwrap_or(0),
            name: f.name,
        })
        .collect();
    Ok(Json(serde_json::json!({ "files": files })))
}

/// Get file details
///
/// GET /putio/files/:id
async fn get_file(
    State(state): State<AppState>,
    Path(file_id): Path<RemoteId>,
) -> Result<Json<FileResponse>, ApiError> {
    files::get_file(&state.client, file_id).await.map(Json)
}

/// Delete a file or folder
///
/// DELETE /putio/files/:id?recursive=true
///
/// Refuses (409) a file the queue still needs: pending, downloading or paused (R11).
/// Without a database (dev mode) there is no queue to check.
async fn delete_file(
    State(state): State<AppState>,
    Path(file_id): Path<RemoteId>,
) -> Result<Json<SuccessResponse>, ApiError> {
    if !queued_names(&state, std::slice::from_ref(&file_id))
        .await?
        .is_empty()
    {
        return Err(
            ApiError::Conflict("File is queued or downloading".to_string())
                .with_details("Skip or cancel it first"),
        );
    }

    let request = DeleteFilesRequest {
        file_ids: vec![file_id],
    };

    files::delete_files(&state.client, request).await.map(Json)
}

/// Delete several files or folders with one Put.io call (feature 008)
///
/// POST /putio/files/delete `{"file_ids": [1, 2]}`
///
/// Refuses (409) the whole request, deleting nothing, when any file is one the queue still
/// needs, naming them in `details` (research R6).
async fn delete_many(
    State(state): State<AppState>,
    request: Result<Json<DeleteFilesRequest>, JsonRejection>,
) -> Result<Json<SuccessResponse>, ApiError> {
    let Json(request) = request.map_err(|rejection| ApiError::BadRequest(rejection.body_text()))?;
    let file_ids = unique_ids(request.file_ids)?;

    let kept = queued_names(&state, &file_ids).await?;
    if !kept.is_empty() {
        return Err(ApiError::Conflict(format!(
            "{} of {} items are queued or downloading",
            kept.len(),
            file_ids.len()
        ))
        .with_details(format!("Skip or cancel them first: {}", kept.join(", "))));
    }

    let count = file_ids.len();
    let response = files::delete_files(&state.client, DeleteFilesRequest { file_ids }).await?;
    tracing::info!(count, "Deleted Put.io files");
    Ok(Json(response))
}

/// Names of the files among `file_ids` the queue still needs: pending, downloading or
/// paused (R11). Without a database (dev mode) there is no queue to check.
async fn queued_names(state: &AppState, file_ids: &[RemoteId]) -> Result<Vec<String>, ApiError> {
    let Some(db) = &state.database else {
        return Ok(Vec::new());
    };
    let mut names = Vec::new();
    for file_id in file_ids {
        let row =
            db.queue().get_by_file_id(file_id).await.map_err(|e| {
                ApiError::InternalError(format!("Failed to check the queue: {}", e))
            })?;
        if let Some(row) = row.filter(|r| QUEUED.contains(&r.status.as_str())) {
            names.push(row.filename);
        }
    }
    Ok(names)
}

/// Get download URL for a file
///
/// GET /putio/files/:id/download
async fn get_download_url(
    State(state): State<AppState>,
    Path(file_id): Path<RemoteId>,
) -> Result<Json<serde_json::Value>, ApiError> {
    // Return the Put.io download URL (from the shared client, so it follows its base URL)
    let url = state.client.download_link(file_id.clone()).await?;
    Ok(Json(serde_json::json!({
        "download_url": url,
        "file_id": file_id
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_router_creation() {
        let _router = router();
    }
}
