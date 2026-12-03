//! `putio-sync folder confirm` (feature 073): mark a folder as the real download folder
//!
//! Writes `.putio-sync-folder` into the folder so downloads held for a missing marker go
//! on. It never creates the folder: a folder that does not exist is a share that is not
//! mounted, or a typo.

use anyhow::{bail, Result};
use putio_sync_core::config::Config;
use putio_sync_core::download_folder::MARKER_FILE;
use putio_sync_core::t;
use std::path::{Path, PathBuf};

/// Mark `path`, or the configured download folder when it is `None`
pub async fn execute_confirm(path: Option<PathBuf>, config_path: Option<PathBuf>) -> Result<()> {
    let dir = match path {
        Some(path) => path,
        None => {
            let config_path = match config_path {
                Some(p) => p,
                None => Config::default_path()?,
            };
            Config::load(&config_path)?.download.target_directory
        }
    };
    println!("{}", confirm(&dir)?);
    Ok(())
}

/// Write the marker into `dir`; the line to print, or why it could not be written
pub fn confirm(dir: &Path) -> Result<String> {
    let shown = dir.display().to_string();
    if !dir.is_dir() {
        bail!(
            "{}",
            t!(
                "{0} does not exist. Mount the share or check the path; putio-sync does not create it.",
                shown
            )
        );
    }
    if let Err(e) = putio_sync_core::setup::write_folder_marker(dir) {
        bail!(
            "{}",
            t!("Could not write {0} into {1}: {2}", MARKER_FILE, shown, e)
        );
    }
    Ok(t!(
        "{0} is the download folder. Downloads held for its marker go on within a few seconds.",
        shown
    )
    .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirm_writes_the_marker() {
        let dir = tempfile::tempdir().unwrap();
        let line = confirm(dir.path()).unwrap();
        assert!(line.contains("is the download folder"), "{line}");
        assert!(dir.path().join(MARKER_FILE).is_file());
        // Again is fine
        confirm(dir.path()).unwrap();
    }

    #[test]
    fn confirm_never_creates_a_missing_folder() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("share").join("downloads");
        let err = confirm(&missing).unwrap_err().to_string();
        assert!(err.contains("does not exist"), "{err}");
        assert!(!missing.exists());
        assert!(!dir.path().join("share").exists());
    }

    #[cfg(unix)]
    #[test]
    fn confirm_reports_a_folder_it_cannot_write_to() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let locked = dir.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
        let answer = confirm(&locked);
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Root can write anyway; only check the message when it was refused
        if let Err(e) = answer {
            assert!(e.to_string().contains("Could not write"), "{e}");
        }
    }
}
