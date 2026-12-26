//! Database models for SQLite storage

use putio_sync_client::RemoteId;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

/// Queue item status
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueueStatus {
    /// Item is pending download
    Pending,
    /// Item is currently being downloaded
    Downloading,
    /// Item download is paused
    Paused,
    /// Item download completed
    Completed,
    /// Item download failed
    Failed,
}

impl std::fmt::Display for QueueStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            QueueStatus::Pending => write!(f, "pending"),
            QueueStatus::Downloading => write!(f, "downloading"),
            QueueStatus::Paused => write!(f, "paused"),
            QueueStatus::Completed => write!(f, "completed"),
            QueueStatus::Failed => write!(f, "failed"),
        }
    }
}

impl std::str::FromStr for QueueStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "pending" => Ok(QueueStatus::Pending),
            "downloading" => Ok(QueueStatus::Downloading),
            "paused" => Ok(QueueStatus::Paused),
            "completed" => Ok(QueueStatus::Completed),
            "failed" => Ok(QueueStatus::Failed),
            _ => Err(format!("Invalid queue status: {}", s)),
        }
    }
}

/// Queue item in the database
#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct QueueItem {
    /// Primary key
    pub id: i64,
    /// Put.io file ID
    pub file_id: RemoteId,
    /// Original filename
    pub filename: String,
    /// File size in bytes
    pub file_size: i64,
    /// Download URL
    pub download_url: String,
    /// Relative path from root (for maintaining directory structure)
    pub relative_path: String,
    /// Priority (higher = downloaded first)
    pub priority: i64,
    /// Queue status
    pub status: String,
    /// Timestamp when item was added
    pub created_at: String,
    /// Timestamp when item was last updated
    pub updated_at: String,
    /// Numbered file name chosen for "keep both", kept across restarts (feature 040)
    pub save_as: Option<String>,
    /// Never give this file a numbered name (Radarr/Sonarr items, feature 040)
    pub fixed_path: bool,
    /// Queued by a verify run after a mismatch: overwrite whatever is at the path
    /// (feature 034)
    #[sqlx(default)]
    pub redownload: bool,
    /// The token of the claim a worker holds on this row, new for each claim; 0 when no
    /// claim was made since the column was added (plan 69). Internal: never sent out.
    #[sqlx(default)]
    #[serde(skip)]
    pub claim: i64,
}

impl QueueItem {
    /// Get the queue status as enum
    pub fn status_enum(&self) -> Result<QueueStatus, String> {
        self.status.parse()
    }
}

/// Download status
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    /// Download completed successfully
    Completed,
    /// Download is in progress
    InProgress,
    /// Download failed
    Failed,
}

impl std::fmt::Display for DownloadStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DownloadStatus::Completed => write!(f, "completed"),
            DownloadStatus::InProgress => write!(f, "in_progress"),
            DownloadStatus::Failed => write!(f, "failed"),
        }
    }
}

impl std::str::FromStr for DownloadStatus {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "completed" => Ok(DownloadStatus::Completed),
            "in_progress" => Ok(DownloadStatus::InProgress),
            "failed" => Ok(DownloadStatus::Failed),
            _ => Err(format!("Invalid download status: {}", s)),
        }
    }
}

/// Download record in the database
#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct Download {
    /// Primary key
    pub id: i64,
    /// Put.io file ID
    pub file_id: RemoteId,
    /// Original filename
    pub filename: String,
    /// File size in bytes
    pub file_size: i64,
    /// Local filesystem path
    pub local_path: String,
    /// Timestamp when download completed
    pub downloaded_at: String, // SQLite datetime as string
    /// Download status (completed, in_progress, failed)
    pub status: String,
    /// Number of retry attempts
    pub retry_count: i64,
    /// Put.io's CRC32 when the file was downloaded (feature 034)
    #[sqlx(default)]
    pub crc32: Option<String>,
    /// How the download was checked: `crc32`, `size` or `none`
    #[sqlx(default)]
    pub verify: Option<String>,
    /// When it last passed a check (download or verify run)
    #[sqlx(default)]
    pub verified_at: Option<String>,
}

impl Download {
    /// Get the download status as enum
    pub fn status_enum(&self) -> Result<DownloadStatus, String> {
        self.status.parse()
    }
}

/// History action type
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HistoryAction {
    /// File was downloaded
    Downloaded,
    /// File was deleted
    Deleted,
}

impl std::fmt::Display for HistoryAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HistoryAction::Downloaded => write!(f, "downloaded"),
            HistoryAction::Deleted => write!(f, "deleted"),
        }
    }
}

impl std::str::FromStr for HistoryAction {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "downloaded" => Ok(HistoryAction::Downloaded),
            "deleted" => Ok(HistoryAction::Deleted),
            _ => Err(format!("Invalid history action: {}", s)),
        }
    }
}

/// Download history record
#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct DownloadHistory {
    /// Primary key
    pub id: i64,
    /// Put.io file ID
    pub file_id: RemoteId,
    /// Original filename
    pub filename: String,
    /// File size in bytes
    pub file_size: i64,
    /// File extension (normalized to lowercase)
    pub extension: Option<String>,
    /// Action performed (downloaded, deleted)
    pub action: String,
    /// Timestamp when action occurred
    pub timestamp: String, // SQLite datetime as string
    /// Duration in seconds (for downloads)
    pub duration_seconds: Option<i64>,
    /// Average download speed in bytes/sec
    pub average_speed: Option<i64>,
    /// Path the download was written to, when known (feature 040)
    pub local_path: Option<String>,
    /// What happened to a file that already existed locally (feature 040)
    pub outcome: Option<String>,
    /// How the download was checked: `crc32`, `size` or `none`; NULL before 034
    #[sqlx(default)]
    pub verify: Option<String>,
    /// Re-downloads after a mismatch it took (feature 034)
    #[sqlx(default)]
    pub redownloads: Option<i64>,
}

impl DownloadHistory {
    /// Get the action as enum
    pub fn action_enum(&self) -> Result<HistoryAction, String> {
        self.action.parse()
    }
}

/// Download statistics
#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct DownloadStats {
    /// Primary key (always 1)
    pub id: i64,
    /// Total number of downloads
    pub total_downloads: i64,
    /// Total bytes downloaded
    pub total_bytes: i64,
    /// Total time spent downloading in seconds
    pub total_time_seconds: i64,
    /// Last time stats were updated
    pub last_updated: String, // SQLite datetime as string
}

/// Processed torrent record
#[derive(Debug, Clone, FromRow, Serialize, Deserialize)]
pub struct ProcessedTorrent {
    /// Primary key
    pub id: i64,
    /// Original file path
    pub file_path: String,
    /// SHA-256 checksum of file contents or magnet link
    pub file_checksum: String,
    /// File size in bytes (0 for magnet links)
    pub file_size: i64,
    /// Magnet link content (for .magnet files)
    pub magnet_link: Option<String>,
    /// Timestamp when torrent was processed
    pub processed_at: String, // SQLite datetime as string
}

/// Kind of Put.io transfer a download came from (feature 006)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceType {
    /// A torrent (magnet link or .torrent file)
    Torrent,
    /// A plain URL
    Url,
    /// Anything else Put.io reports (playlists, streams)
    Other,
}

impl SourceType {
    /// The value stored in `download_sources.source_type`
    pub fn as_str(self) -> &'static str {
        match self {
            SourceType::Torrent => "torrent",
            SourceType::Url => "url",
            SourceType::Other => "other",
        }
    }

    /// Map Put.io's transfer `type` (`TORRENT`, `URL`, ...) to a source type
    pub fn from_putio(transfer_type: Option<&str>) -> Self {
        match transfer_type.map(str::to_ascii_uppercase).as_deref() {
            Some("TORRENT") => SourceType::Torrent,
            Some("URL") => SourceType::Url,
            _ => SourceType::Other,
        }
    }
}

impl std::str::FromStr for SourceType {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "torrent" => Ok(SourceType::Torrent),
            "url" => Ok(SourceType::Url),
            "other" => Ok(SourceType::Other),
            _ => Err(format!("Invalid source type: {}", s)),
        }
    }
}

/// How a download reached Put.io (feature 006, R11)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Origin {
    /// The watcher uploaded it from a watch folder
    Watch,
    /// Added through the putio-sync web UI or API
    Manual,
    /// A transfer putio-sync didn't create (Put.io website, apps, RSS)
    Putio,
    /// No matching transfer: an upload, or a transfer Put.io already cleared
    Unknown,
}

impl Origin {
    /// The value stored in `origin` columns
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::Watch => "watch",
            Origin::Manual => "manual",
            Origin::Putio => "putio",
            Origin::Unknown => "unknown",
        }
    }
}

impl std::str::FromStr for Origin {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "watch" => Ok(Origin::Watch),
            "manual" => Ok(Origin::Manual),
            "putio" => Ok(Origin::Putio),
            "unknown" => Ok(Origin::Unknown),
            _ => Err(format!("Invalid origin: {}", s)),
        }
    }
}

/// Where a queued Put.io file came from (feature 006). Holds a tracker's host name
/// only, never its address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadSource {
    /// The Put.io transfer the file was matched to
    pub transfer_id: Option<RemoteId>,
    /// The transfer's kind; `None` when no transfer matched
    pub source_type: Option<SourceType>,
    /// The tracker's host name, lower case
    pub tracker_host: Option<String>,
    /// A private torrent (no DHT or PEX)
    pub is_private: bool,
    /// How the file reached Put.io
    pub origin: Origin,
    /// The watch folder, for `Origin::Watch`
    pub watch_folder: Option<String>,
    /// The top-level Put.io folder the file was synced from, `(root)` at the root
    pub putio_folder: Option<String>,
}

/// A transfer putio-sync created, and how (feature 006, R11)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferOrigin {
    /// `Origin::Watch` or `Origin::Manual`
    pub origin: Origin,
    /// The watch folder, for `Origin::Watch`
    pub watch_folder: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_download_status_display() {
        assert_eq!(DownloadStatus::Completed.to_string(), "completed");
        assert_eq!(DownloadStatus::InProgress.to_string(), "in_progress");
        assert_eq!(DownloadStatus::Failed.to_string(), "failed");
    }

    #[test]
    fn test_download_status_from_str() {
        assert_eq!(
            "completed".parse::<DownloadStatus>().unwrap(),
            DownloadStatus::Completed
        );
        assert_eq!(
            "in_progress".parse::<DownloadStatus>().unwrap(),
            DownloadStatus::InProgress
        );
        assert_eq!(
            "failed".parse::<DownloadStatus>().unwrap(),
            DownloadStatus::Failed
        );
        assert!("invalid".parse::<DownloadStatus>().is_err());
    }

    #[test]
    fn test_source_type_from_putio() {
        assert_eq!(SourceType::from_putio(Some("TORRENT")), SourceType::Torrent);
        assert_eq!(SourceType::from_putio(Some("url")), SourceType::Url);
        assert_eq!(SourceType::from_putio(Some("PLAYLIST")), SourceType::Other);
        assert_eq!(SourceType::from_putio(None), SourceType::Other);
    }

    #[test]
    fn test_origin_round_trip() {
        for origin in [
            Origin::Watch,
            Origin::Manual,
            Origin::Putio,
            Origin::Unknown,
        ] {
            assert_eq!(origin.as_str().parse::<Origin>().unwrap(), origin);
        }
        assert!("upload".parse::<Origin>().is_err());
    }

    #[test]
    fn test_history_action_display() {
        assert_eq!(HistoryAction::Downloaded.to_string(), "downloaded");
        assert_eq!(HistoryAction::Deleted.to_string(), "deleted");
    }

    #[test]
    fn test_history_action_from_str() {
        assert_eq!(
            "downloaded".parse::<HistoryAction>().unwrap(),
            HistoryAction::Downloaded
        );
        assert_eq!(
            "deleted".parse::<HistoryAction>().unwrap(),
            HistoryAction::Deleted
        );
        assert!("invalid".parse::<HistoryAction>().is_err());
    }
}
