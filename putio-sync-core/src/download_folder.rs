//! Why the download folder is not available (feature 073)
//!
//! A download folder on a share that is not mounted looks like an empty folder, or no
//! folder at all. Downloading into it and then deleting the Put.io copy loses the file
//! once the share is mounted over it, so downloads and Put.io deletes wait while the
//! folder fails one of these rules.

use serde::{Deserialize, Serialize};

/// The file that marks a folder as putio-sync's download folder. Only its presence is
/// checked; what it says is for people.
pub const MARKER_FILE: &str = ".putio-sync-folder";

/// Why the download folder is not available. The string forms are a closed set used in
/// metrics labels, events, waiting reasons and the API; they never change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderReason {
    /// The folder does not exist, or is not a folder
    Missing,
    /// It exists, but has no [`MARKER_FILE`] and the marker rule is on
    Marker,
    /// putio-sync can't write to it
    Unwritable,
    /// The check did not answer in time (a share that stopped responding)
    Timeout,
}

impl FolderReason {
    /// Every reason, in a fixed order
    pub const ALL: [FolderReason; 4] = [
        FolderReason::Missing,
        FolderReason::Marker,
        FolderReason::Unwritable,
        FolderReason::Timeout,
    ];

    /// The reason's fixed name
    pub fn as_str(self) -> &'static str {
        match self {
            FolderReason::Missing => "missing",
            FolderReason::Marker => "marker",
            FolderReason::Unwritable => "unwritable",
            FolderReason::Timeout => "timeout",
        }
    }
}

impl std::fmt::Display for FolderReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_never_change() {
        let names: Vec<_> = FolderReason::ALL.iter().map(|r| r.as_str()).collect();
        assert_eq!(names, ["missing", "marker", "unwritable", "timeout"]);
    }

    #[test]
    fn serde_uses_the_names() {
        for reason in FolderReason::ALL {
            let json = serde_json::to_string(&reason).unwrap();
            assert_eq!(json, format!("\"{}\"", reason.as_str()));
            assert_eq!(serde_json::from_str::<FolderReason>(&json).unwrap(), reason);
        }
    }
}
