//! Transfer-related request and response models

use putio_sync_client::RemoteId;
use putio_sync_core::stall::Stall;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

/// Request to add a new transfer
#[derive(Debug, Deserialize)]
pub struct AddTransferRequest {
    /// URL (magnet link or torrent URL)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Torrent file data (base64 encoded)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_data: Option<String>,
    /// Parent folder ID (default: 0 for root)
    #[serde(default)]
    pub parent_id: RemoteId,
    /// Which of its files to download (feature 070), for a `.torrent` whose file list
    /// the preview gave
    #[serde(default)]
    pub choice: Option<ChoiceRequest>,
    /// Download nothing until the files are picked (feature 070): for a magnet link,
    /// whose file list is not known until Put.io has fetched it
    #[serde(default)]
    pub choose_first: bool,
    /// The provider to add to, when several are in use (feature 071). Unset: the one
    /// that holds `parent_id`, else the default provider.
    #[serde(default)]
    pub provider: Option<String>,
}

/// What a file choice does with a file it does not name (feature 070)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Others {
    Download,
    Skip,
}

/// One file of a choice
#[derive(Debug, Clone, Deserialize)]
pub struct FileFlag {
    /// Path under the item the transfer makes on Put.io
    pub path: String,
    pub wanted: bool,
}

/// Which files of a transfer to download: `PUT /putio/transfers/{id}/choice`
#[derive(Debug, Clone, Deserialize)]
pub struct ChoiceRequest {
    /// Files not named in `files`, such as ones that show up later
    pub others: Others,
    #[serde(default)]
    pub files: Vec<FileFlag>,
    /// Download nothing until the files are picked: only with `others: "skip"` and no
    /// files, for a transfer Put.io has not listed the files of yet
    #[serde(default)]
    pub pending: bool,
}

/// The stored choice of a transfer
#[derive(Debug, Serialize)]
pub struct ChoiceView {
    pub others: Others,
    /// Added to wait until its files are picked, and not picked yet
    pub pending: bool,
}

/// One file of a transfer in the file picker
#[derive(Debug, Serialize)]
pub struct TransferFileResponse {
    pub file_id: RemoteId,
    /// Path under the item the transfer made on Put.io
    pub path: String,
    pub size: i64,
    /// Whether the choice downloads it; `true` with no choice (the rules decide)
    pub wanted: bool,
    /// `done`, a queue status (`pending`, `downloading`, `paused`, `failed`), or `none`
    pub state: String,
    /// `not_chosen` for a file the choice leaves on Put.io
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<putio_sync_download::Waiting>,
}

/// `GET /putio/transfers/{id}/files`
#[derive(Debug, Serialize)]
pub struct TransferFilesResponse {
    pub transfer_id: RemoteId,
    pub name: String,
    /// Put.io has made the transfer's files, so they can be listed
    pub ready: bool,
    pub choice: Option<ChoiceView>,
    pub files: Vec<TransferFileResponse>,
}

/// `PUT /putio/transfers/{id}/choice`
#[derive(Debug, Serialize)]
pub struct ChoiceSavedResponse {
    pub message: String,
    /// Queue rows removed because the choice leaves their file out
    pub removed: usize,
}

/// `POST /putio/transfers/preview`
#[derive(Debug, Deserialize)]
pub struct PreviewRequest {
    /// Torrent file data (base64 encoded)
    pub file_data: String,
}

/// One file of a `.torrent`
#[derive(Debug, Serialize)]
pub struct PreviewFile {
    /// The path it will have in a choice
    pub path: String,
    pub size: u64,
}

/// The files of a `.torrent`, before it is added
#[derive(Debug, Serialize)]
pub struct PreviewResponse {
    pub name: String,
    pub files: Vec<PreviewFile>,
}

/// Request to cancel transfers
#[derive(Debug, Deserialize)]
pub struct CancelTransfersRequest {
    /// Transfer IDs to cancel
    pub transfer_ids: Vec<RemoteId>,
}

/// Transfer information response
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TransferResponse {
    /// Transfer ID
    pub id: RemoteId,
    /// Transfer name
    pub name: String,
    /// Transfer status
    pub status: String,
    /// File size in bytes
    pub size: i64,
    /// Download progress (0-100)
    pub percent_done: i32,
    /// Download speed in bytes/sec
    #[serde(skip_serializing_if = "Option::is_none")]
    pub down_speed: Option<i64>,
    /// Upload speed in bytes/sec
    #[serde(skip_serializing_if = "Option::is_none")]
    pub up_speed: Option<i64>,
    /// Error message (if failed)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    /// Creation date
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// Put.io transfer type (`TORRENT`, `URL`, ...)
    pub transfer_type: Option<String>,
    /// Tracker host name only, never the tracker address (feature 006)
    pub tracker_host: Option<String>,
    /// Share of the torrent the swarm can supply (0-100); below 100 the last pieces may
    /// never arrive
    #[serde(skip_serializing_if = "Option::is_none")]
    pub availability: Option<i32>,
    /// Magnet link, when the transfer has one (feature 007)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub magnet: Option<String>,
    /// Set while the transfer is stalled (feature 007)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stall: Option<StallInfo>,
    /// `chosen` when its files were picked by hand, `pending` while it waits for that
    /// (feature 070); set by the transfer list
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice: Option<String>,
    /// The provider that holds the transfer, given when several are in use (feature
    /// 071); set by the transfer list. Absent with one provider, as it always was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
}

/// A stalled transfer's verdict as the API reports it
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct StallInfo {
    /// Last progress, Unix seconds
    pub since: u64,
    /// Seconds since the last progress, at response time
    pub seconds: u64,
    /// `availability N%`, `no peers` or `no progress`
    pub reason: String,
}

impl StallInfo {
    /// `stall` as seen at `now`
    pub fn new(stall: &Stall, now: SystemTime) -> Self {
        Self {
            since: stall
                .since
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            seconds: now.duration_since(stall.since).map_or(0, |d| d.as_secs()),
            reason: stall.reason.label(),
        }
    }
}

/// Answer to `POST /putio/transfers/{id}/readd`
#[derive(Debug, Serialize, Deserialize)]
pub struct ReaddResponse {
    /// The transfer that was cancelled
    pub cancelled_id: i64,
    /// The transfer Put.io created from the same magnet
    pub transfer: TransferResponse,
}

/// Which transfers `POST /putio/transfers/clear` removes (feature 008, R4)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StatusGroup {
    /// Completed or seeding: the files are already in the account
    Completed,
    /// Error or failed
    Failed,
    /// Both of the above
    Finished,
}

impl StatusGroup {
    /// Whether a Put.io transfer status belongs to the group (case-insensitive)
    pub fn matches(self, status: &str) -> bool {
        let status = status.to_ascii_uppercase();
        let completed = matches!(status.as_str(), "COMPLETED" | "SEEDING");
        let failed = matches!(status.as_str(), "ERROR" | "FAILED");
        match self {
            StatusGroup::Completed => completed,
            StatusGroup::Failed => failed,
            StatusGroup::Finished => completed || failed,
        }
    }
}

/// Request body of `POST /putio/transfers/clear`; `dry_run` is required so nothing is
/// cleared by accident
#[derive(Debug, Deserialize)]
pub struct ClearRequest {
    /// Which transfers to clear
    pub status: StatusGroup,
    /// Report what would be cleared without clearing
    pub dry_run: bool,
}

/// A transfer a clear removed (or would)
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct ClearedTransfer {
    /// Transfer ID
    pub id: RemoteId,
    /// Transfer name
    pub name: String,
    /// Put.io status when listed
    pub status: String,
}

/// Answer to `POST /putio/transfers/clear`
#[derive(Debug, Serialize, Deserialize)]
pub struct ClearResponse {
    /// The group that was asked for
    pub status: StatusGroup,
    /// Whether this was a preview
    pub dry_run: bool,
    /// How many transfers were cleared (or would be)
    pub count: usize,
    /// The transfers cleared (or that would be)
    pub transfers: Vec<ClearedTransfer>,
}

/// A transfer Put.io refused to retry
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct RetryFailure {
    /// Transfer ID
    pub id: RemoteId,
    /// Why the provider refused
    pub error: String,
}

/// Answer to `POST /putio/transfers/retry`
#[derive(Debug, Serialize, Deserialize, Default)]
pub struct RetryManyResponse {
    /// Transfers their provider accepted, in request order
    pub retried: Vec<RemoteId>,
    /// Transfers their provider refused
    pub failed: Vec<RetryFailure>,
}

impl From<putio_sync_client::Transfer> for TransferResponse {
    fn from(transfer: putio_sync_client::Transfer) -> Self {
        let tracker_host = transfer.any_tracker_host();
        Self {
            availability: transfer.availability,
            // A private tracker's magnet can hold its passkey: Re-add uses it server side,
            // but only public magnets leave the API (for Copy magnet)
            magnet: transfer
                .magnet()
                .filter(|_| !transfer.is_private)
                .map(str::to_string),
            stall: None,
            choice: None,
            provider: None,
            id: transfer.id,
            name: transfer.name,
            status: transfer.status,
            size: transfer.size.unwrap_or(0),
            percent_done: transfer.percent_done.unwrap_or(0),
            down_speed: transfer.down_speed,
            up_speed: transfer.up_speed,
            error_message: transfer.error_message,
            created_at: Some(transfer.created_at),
            transfer_type: transfer.transfer_type,
            tracker_host,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_add_transfer_request_url() {
        let json = r#"{"url": "magnet:?xt=urn:btih:test", "parent_id": 123}"#;
        let req: AddTransferRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.url, Some("magnet:?xt=urn:btih:test".to_string()));
        assert_eq!(req.parent_id, 123);
        assert!(req.file_data.is_none());
    }

    #[test]
    fn test_add_transfer_request_defaults() {
        let json = r#"{"url": "magnet:?xt=urn:btih:test"}"#;
        let req: AddTransferRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.parent_id, 0);
    }

    #[test]
    fn test_cancel_transfers_request() {
        let json = r#"{"transfer_ids": [1, 2, 3]}"#;
        let req: CancelTransfersRequest = serde_json::from_str(json).unwrap();
        assert_eq!(req.transfer_ids, vec![1, 2, 3]);
    }

    #[test]
    fn test_status_groups() {
        for (status, completed, failed) in [
            ("COMPLETED", true, false),
            ("seeding", true, false),
            ("ERROR", false, true),
            ("FAILED", false, true),
            ("DOWNLOADING", false, false),
            ("IN_QUEUE", false, false),
        ] {
            assert_eq!(
                StatusGroup::Completed.matches(status),
                completed,
                "{status}"
            );
            assert_eq!(StatusGroup::Failed.matches(status), failed, "{status}");
            assert_eq!(
                StatusGroup::Finished.matches(status),
                completed || failed,
                "{status}"
            );
        }
    }

    #[test]
    fn test_clear_request_needs_dry_run() {
        assert!(serde_json::from_str::<ClearRequest>(r#"{"status":"failed"}"#).is_err());
        assert!(
            serde_json::from_str::<ClearRequest>(r#"{"status":"done","dry_run":true}"#).is_err()
        );
        let req: ClearRequest =
            serde_json::from_str(r#"{"status":"finished","dry_run":false}"#).unwrap();
        assert_eq!(req.status, StatusGroup::Finished);
        assert!(!req.dry_run);
    }

    #[test]
    fn test_transfer_response_serialization() {
        let response = TransferResponse {
            id: 123.into(),
            name: "test.torrent".to_string(),
            status: "DOWNLOADING".to_string(),
            size: 1024000,
            percent_done: 50,
            down_speed: Some(102400),
            up_speed: Some(10240),
            error_message: None,
            created_at: Some("2024-01-01".to_string()),
            transfer_type: Some("TORRENT".to_string()),
            tracker_host: None,
            availability: None,
            magnet: None,
            stall: None,
            choice: None,
            provider: None,
        };

        let json = serde_json::to_string(&response).unwrap();
        assert!(json.contains("test.torrent"));
        assert!(json.contains("DOWNLOADING"));
    }
}
