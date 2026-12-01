//! File handler implementations

use crate::error::ApiResult;
use crate::models::files::{DeleteFilesRequest, FileResponse, ListFilesRequest};
use crate::models::{ListResponse, SuccessResponse};
use putio_sync_client::RemoteId;
use putio_sync_client::{putio_for, Feature, Provider};

/// List files from Put.io
///
/// # Arguments
///
/// * `client` - The shared Put.io client from `AppState`
/// * `request` - List files request parameters
///
/// # Returns
///
/// List of files matching the request criteria
pub async fn list_files(
    client: &dyn Provider,
    request: ListFilesRequest,
) -> ApiResult<ListResponse<FileResponse>> {
    // Determine which parent ID to use
    let parent_id = if let Some(path) = &request.path {
        // Resolve path to ID
        // Looking a path up is Put.io's own
        putio_for(client, Feature::Folders)?
            .resolve_path(path)
            .await?
            .into()
    } else {
        request.parent_id
    };

    // List files
    let files_response = client.list_files(parent_id).await?;

    // Convert to response models
    // With several providers each row says whose it is (071)
    let several = client.members().is_some();
    let file_responses: Vec<FileResponse> = files_response
        .files
        .into_iter()
        .map(|entry| {
            let provider = several
                .then(|| putio_sync_client::owner(client, &entry.id).ok())
                .flatten()
                .map(|owner| owner.name().to_string());
            FileResponse {
                provider,
                ..FileResponse::from(entry)
            }
        })
        .collect();

    Ok(ListResponse::new(file_responses))
}

/// Get a single file by ID
///
/// # Arguments
///
/// * `client` - The shared Put.io client from `AppState`
/// * `file_id` - File ID to retrieve
///
/// # Returns
///
/// File information
pub async fn get_file(
    client: &dyn Provider,
    file_id: impl Into<RemoteId>,
) -> ApiResult<FileResponse> {
    let file_id: RemoteId = file_id.into();
    // Get file
    let file = client.file(file_id).await?;

    Ok(FileResponse::from(file))
}

/// Delete files from Put.io
///
/// # Arguments
///
/// * `client` - The shared Put.io client from `AppState`
/// * `request` - Delete files request with file IDs
///
/// # Returns
///
/// Success response
pub async fn delete_files(
    client: &dyn Provider,
    request: DeleteFilesRequest,
) -> ApiResult<SuccessResponse> {
    // Delete files
    let ids = request.file_ids.to_vec();
    client.delete_files(ids).await?;

    Ok(SuccessResponse {
        message: format!("Successfully deleted {} file(s)", request.file_ids.len()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_list_files_request_construction() {
        let request = ListFilesRequest {
            parent_id: 123.into(),
            path: None,
            filter: Some("*.txt".to_string()),
            recursive: true,
        };

        assert_eq!(request.parent_id, 123);
        assert!(request.recursive);
        assert_eq!(request.filter, Some("*.txt".to_string()));
    }

    #[test]
    fn test_delete_files_request_construction() {
        let request = DeleteFilesRequest {
            file_ids: vec![1.into(), 2.into(), 3.into()],
        };

        assert_eq!(request.file_ids.len(), 3);
    }
}
