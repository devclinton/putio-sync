//! File-related request and response models

use putio_sync_client::RemoteId;
use serde::{Deserialize, Serialize};

/// `?q=` for the file searches, trimmed
#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    pub q: String,
}

impl SearchQuery {
    /// The search text: 2 to 200 characters once trimmed
    pub fn text(&self) -> Result<&str, crate::error::ApiError> {
        let q = self.q.trim();
        match q.chars().count() {
            0..=1 => Err(crate::error::ApiError::BadRequest(
                "Type at least 2 characters".to_string(),
            )),
            201.. => Err(crate::error::ApiError::BadRequest(
                "Search is limited to 200 characters".to_string(),
            )),
            _ => Ok(q),
        }
    }
}

/// Request to list files
#[derive(Debug, Deserialize)]
pub struct ListFilesRequest {
    /// Parent folder ID (default: 0 for root)
    #[serde(default)]
    pub parent_id: RemoteId,
    /// Path to list (alternative to parent_id)
    pub path: Option<String>,
    /// Filter pattern (glob)
    pub filter: Option<String>,
    /// Recursive listing
    #[serde(default)]
    pub recursive: bool,
}

/// Request to delete files
#[derive(Debug, Deserialize)]
pub struct DeleteFilesRequest {
    /// File IDs to delete
    pub file_ids: Vec<RemoteId>,
}

/// File information response
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct FileResponse {
    /// File ID
    pub id: RemoteId,
    /// File name
    pub name: String,
    /// File size in bytes
    pub size: i64,
    /// File type (file or folder)
    pub file_type: String,
    /// Content type (MIME type)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Creation date
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// Parent folder ID
    pub parent_id: Option<RemoteId>,
    /// The provider that holds the file, given when several are in use (feature 071).
    /// Absent with one provider, as it always was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
}

impl From<putio_sync_client::FileEntry> for FileResponse {
    fn from(entry: putio_sync_client::FileEntry) -> Self {
        Self {
            id: entry.id,
            name: entry.name,
            size: entry.size,
            file_type: entry.file_type,
            content_type: entry.content_type,
            created_at: entry.created_at,
            parent_id: entry.parent_id,
            provider: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_list_files_request_deserialization() {
        let json = r#"{"parent_id": 123, "recursive": true}"#;
        let req: ListFilesRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.parent_id, 123);
        assert!(req.recursive);
        assert!(req.path.is_none());
        assert!(req.filter.is_none());
    }

    #[test]
    fn test_list_files_request_defaults() {
        let json = r#"{}"#;
        let req: ListFilesRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.parent_id, 0);
        assert!(!req.recursive);
    }

    #[test]
    fn test_delete_files_request() {
        let json = r#"{"file_ids": [1, 2, 3]}"#;
        let req: DeleteFilesRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.file_ids, vec![1, 2, 3]);
    }

    #[test]
    fn test_file_response_serialization() {
        let response = FileResponse {
            id: 123.into(),
            name: "test.txt".to_string(),
            size: 1024,
            file_type: "file".to_string(),
            content_type: Some("text/plain".to_string()),
            created_at: Some("2024-01-01".to_string()),
            parent_id: Some(0.into()),
            provider: None,
        };

        let json = serde_json::to_string(&response).unwrap();
        assert!(
            !json.contains("provider"),
            "one provider: no provider field"
        );
        assert!(json.contains("test.txt"));
        assert!(json.contains("1024"));
    }
}
