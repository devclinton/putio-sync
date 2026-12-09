//! Is the download folder the real one? (feature 073)
//!
//! A share that is not mounted leaves a missing or empty folder at the download path.
//! [`probe`] checks the folder exists, holds the marker file when that rule is on, and
//! can be written to. [`probe_with_timeout`] runs it off the async threads with a time
//! limit, since a `stat` on a share that stopped answering can block for minutes.

use putio_sync_core::download_folder::{FolderReason, MARKER_FILE};
use std::path::Path;
use std::time::Duration;

/// How long a probe may take before the folder counts as unavailable
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// Check `dir`: it exists and is a folder, holds [`MARKER_FILE`] when `require_marker`,
/// and, when `write_test`, a file can be created and removed in it.
pub fn probe(dir: &Path, require_marker: bool, write_test: bool) -> Result<(), FolderReason> {
    match std::fs::metadata(dir) {
        Ok(m) if m.is_dir() => {}
        _ => return Err(FolderReason::Missing),
    }
    if require_marker {
        match std::fs::metadata(dir.join(MARKER_FILE)) {
            Ok(m) if m.is_file() => {}
            _ => return Err(FolderReason::Marker),
        }
    }
    if write_test {
        let test = dir.join(format!(".putio-sync-probe-{}", std::process::id()));
        std::fs::write(&test, b"").map_err(|_| FolderReason::Unwritable)?;
        let _ = std::fs::remove_file(&test);
    }
    Ok(())
}

/// [`probe`] on a blocking thread, counting as [`FolderReason::Timeout`] when it takes
/// longer than [`PROBE_TIMEOUT`]
pub async fn probe_with_timeout(
    dir: &Path,
    require_marker: bool,
    write_test: bool,
) -> Result<(), FolderReason> {
    let dir = dir.to_path_buf();
    run_with_timeout(
        move || probe(&dir, require_marker, write_test),
        PROBE_TIMEOUT,
    )
    .await
}

async fn run_with_timeout<F>(check: F, limit: Duration) -> Result<(), FolderReason>
where
    F: FnOnce() -> Result<(), FolderReason> + Send + 'static,
{
    match tokio::time::timeout(limit, tokio::task::spawn_blocking(check)).await {
        Ok(Ok(answer)) => answer,
        // The thread panicked, or the probe is still stuck: either way, not available
        Ok(Err(_)) | Err(_) => Err(FolderReason::Timeout),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_folder_or_a_file_is_missing() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(
            probe(&tmp.path().join("nope"), false, true),
            Err(FolderReason::Missing)
        );
        let file = tmp.path().join("file");
        std::fs::write(&file, b"").unwrap();
        assert_eq!(probe(&file, false, false), Err(FolderReason::Missing));
    }

    #[test]
    fn the_marker_rule_wants_the_marker_file() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(probe(tmp.path(), true, false), Err(FolderReason::Marker));
        assert_eq!(probe(tmp.path(), false, true), Ok(()));
        // A folder with the marker's name is not the marker
        std::fs::create_dir(tmp.path().join(MARKER_FILE)).unwrap();
        assert_eq!(probe(tmp.path(), true, false), Err(FolderReason::Marker));
        std::fs::remove_dir(tmp.path().join(MARKER_FILE)).unwrap();
        std::fs::write(tmp.path().join(MARKER_FILE), b"x").unwrap();
        assert_eq!(probe(tmp.path(), true, true), Ok(()));
    }

    #[test]
    fn the_write_test_leaves_nothing_behind() {
        let tmp = tempfile::tempdir().unwrap();
        probe(tmp.path(), false, true).unwrap();
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_folder_is_unwritable() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("ro");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
        let answer = probe(&dir, false, true);
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Root can write anywhere; the rule can only be seen as another user
        if unsafe { libc::geteuid() } != 0 {
            assert_eq!(answer, Err(FolderReason::Unwritable));
        }
        assert_eq!(probe(&dir, false, false), Ok(()));
    }

    #[tokio::test]
    async fn a_probe_that_hangs_times_out() {
        let answer = run_with_timeout(
            || {
                std::thread::sleep(Duration::from_millis(500));
                Ok(())
            },
            Duration::from_millis(50),
        )
        .await;
        assert_eq!(answer, Err(FolderReason::Timeout));
    }

    #[tokio::test]
    async fn probe_with_timeout_answers_like_probe() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(probe_with_timeout(tmp.path(), false, true).await, Ok(()));
        assert_eq!(
            probe_with_timeout(&tmp.path().join("x"), false, false).await,
            Err(FolderReason::Missing)
        );
    }
}
