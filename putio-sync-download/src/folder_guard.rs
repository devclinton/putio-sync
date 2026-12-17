//! Is the download folder the real one? (feature 073)
//!
//! A share that is not mounted leaves a missing or empty folder at the download path.
//! [`probe`] checks the folder exists, holds the marker file when that rule is on, and
//! can be written to. [`probe_with_timeout`] runs it off the async threads with a time
//! limit, since a `stat` on a share that stopped answering can block for minutes.

use crate::gates::{Gates, Transition};
use putio_sync_core::download_folder::{FolderReason, MARKER_FILE};
use putio_sync_core::events::{self, Payload};
use putio_sync_db::Database;
use putio_sync_telemetry::{self as telemetry, FolderHeldReason};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tracing::{info, warn};

/// How long a probe may take before the folder counts as unavailable
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// How often the folder is probed
const TICK: Duration = Duration::from_secs(1);

/// How long a passed write test is trusted. Writing every second would wake NAS disks
/// and churn snapshots, so in between only `stat` runs.
const WRITE_TEST_EVERY: Duration = Duration::from_secs(60);

/// How often a folder held for the missing marker is looked at again for earlier
/// downloads (a share mounted after start)
const ADOPT_RETRY: Duration = Duration::from_secs(60);

/// How many recent downloads adoption looks for
const ADOPT_ROWS: i64 = 20;

/// Keeps [`Gates`]' folder state current: probes the download folder once a second off
/// the async threads, and logs, emits an event and sets the gauge when a hold begins
/// or ends (feature 073).
pub struct FolderGuard {
    gates: Arc<Gates>,
    db: Option<Arc<Database>>,
    wake: Arc<Notify>,
    state: tokio::sync::Mutex<ProbeState>,
    /// A blocking probe is still running (one may hang on a dead share)
    busy: Arc<AtomicBool>,
    timeout: Duration,
}

#[derive(Default)]
struct ProbeState {
    /// The folder and when its write test last passed
    write_ok: Option<(PathBuf, Instant)>,
    /// The folder and when adoption last looked at it
    adopt_tried: Option<(PathBuf, Instant)>,
}

/// Clears the busy flag when a blocking probe ends, even by a panic
struct Busy(Arc<AtomicBool>);

impl Drop for Busy {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl std::fmt::Debug for FolderGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FolderGuard")
            .field("folder", &self.gates.folder())
            .finish()
    }
}

impl FolderGuard {
    /// A guard writing into `gates`; `db` lets it adopt a folder that holds earlier
    /// downloads
    pub fn new(gates: Arc<Gates>, db: Option<Arc<Database>>) -> Arc<Self> {
        Self::with_timeout(gates, db, PROBE_TIMEOUT)
    }

    fn with_timeout(gates: Arc<Gates>, db: Option<Arc<Database>>, timeout: Duration) -> Arc<Self> {
        Arc::new(Self {
            gates,
            db,
            wake: Arc::new(Notify::new()),
            state: tokio::sync::Mutex::new(ProbeState::default()),
            busy: Arc::new(AtomicBool::new(false)),
            timeout,
        })
    }

    /// Probe once a second, or at once after [`wake`](Self::wake), until the guard is
    /// dropped. Does nothing outside a tokio runtime.
    pub fn spawn(self: &Arc<Self>) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let guard = Arc::downgrade(self);
        let wake = self.wake.clone();
        handle.spawn(async move {
            loop {
                match guard.upgrade() {
                    Some(guard) => {
                        guard.probe_now().await;
                    }
                    None => break,
                }
                tokio::select! {
                    _ = tokio::time::sleep(TICK) => {}
                    _ = wake.notified() => {}
                }
            }
        });
    }

    /// Probe at once instead of at the next tick (the settings changed)
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// The hold reason after one probe has answered: the last answer, or a probe now
    /// when none has. A queue never claims before the first probe.
    pub async fn ensure_probed(&self) -> Option<FolderReason> {
        let folder = self.gates.folder();
        if folder.probed {
            return folder.reason;
        }
        self.probe_now().await
    }

    /// Probe the folder now and record the answer; `None` is available
    pub async fn probe_now(&self) -> Option<FolderReason> {
        let mut state = self.state.lock().await;
        let rules = self.gates.rules();
        let dir = rules.dir.clone();
        let folder = self.gates.folder();

        if rules.require_marker {
            let due = match &state.adopt_tried {
                Some((tried, at)) if *tried == dir => {
                    folder.reason == Some(FolderReason::Marker) && at.elapsed() >= ADOPT_RETRY
                }
                _ => true,
            };
            if due {
                state.adopt_tried = Some((dir.clone(), Instant::now()));
                self.adopt(&dir).await;
            }
        }

        let write_test = folder.reason.is_some()
            || !folder.probed
            || !matches!(&state.write_ok, Some((d, at)) if *d == dir && at.elapsed() < WRITE_TEST_EVERY);
        let target = dir.clone();
        let require_marker = rules.require_marker;
        let answer = self
            .blocking(move || probe(&target, require_marker, write_test))
            .await
            .and_then(|answer| answer);
        if answer.is_ok() && write_test {
            state.write_ok = Some((dir.clone(), Instant::now()));
        }
        let reason = answer.err();
        self.record(&dir, reason);
        reason
    }

    /// Write the marker into `dir` when it has none and holds a file putio-sync
    /// downloaded, so an upgrade does not hold a folder that is plainly the real one
    async fn adopt(&self, dir: &Path) {
        let Some(db) = &self.db else { return };
        let recorded = match db.downloads().recent_completed_paths(ADOPT_ROWS).await {
            Ok(paths) => paths,
            Err(e) => {
                warn!(error = %e, "Could not read recent downloads to check the download folder");
                return;
            }
        };
        if recorded.is_empty() {
            return;
        }
        let target = dir.to_path_buf();
        if let Ok(true) = self
            .blocking(move || adopt_marker(&target, &recorded))
            .await
        {
            info!(
                dir = %dir.display(),
                "Marked {} as the download folder: it holds files putio-sync downloaded",
                dir.display()
            );
        }
    }

    /// Run `f` on a blocking thread within the time limit. While an earlier one is still
    /// running (stuck on a share), none is started and the answer is a timeout.
    async fn blocking<F, T>(&self, f: F) -> Result<T, FolderReason>
    where
        F: FnOnce() -> T + Send + 'static,
        T: Send + 'static,
    {
        if self.busy.swap(true, Ordering::SeqCst) {
            return Err(FolderReason::Timeout);
        }
        let busy = Busy(self.busy.clone());
        let task = tokio::task::spawn_blocking(move || {
            let _busy = busy;
            f()
        });
        match tokio::time::timeout(self.timeout, task).await {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(_)) | Err(_) => Err(FolderReason::Timeout),
        }
    }

    fn record(&self, dir: &Path, reason: Option<FolderReason>) {
        let transition = self.gates.set_folder(reason);
        telemetry::download::download_folder_held(reason.map(label));
        let path = dir.display().to_string();
        match transition {
            Transition::None => {}
            Transition::Began(reason) => {
                warn!(dir = %path, reason = reason.as_str(), "{}", hold_message(dir, reason));
                events::emit(Payload::DownloadFolderUnavailable(
                    events::DownloadFolderUnavailable { path, reason },
                ));
            }
            Transition::Changed(reason) => {
                warn!(dir = %path, reason = reason.as_str(), "{}", hold_message(dir, reason));
            }
            Transition::Ended(held_secs) => {
                info!(
                    dir = %path,
                    held_secs,
                    "The download folder {path} is available again: downloads go on"
                );
                events::emit(Payload::DownloadFolderBack(events::DownloadFolderBack {
                    path,
                    held_secs,
                }));
            }
        }
    }
}

fn label(reason: FolderReason) -> FolderHeldReason {
    match reason {
        FolderReason::Missing => FolderHeldReason::Missing,
        FolderReason::Marker => FolderHeldReason::Marker,
        FolderReason::Unwritable => FolderHeldReason::Unwritable,
        FolderReason::Timeout => FolderHeldReason::Timeout,
    }
}

/// The log line for a hold, with the fix
fn hold_message(dir: &Path, reason: FolderReason) -> String {
    let dir = dir.display();
    let fix = match reason {
        FolderReason::Missing => format!(
            "{dir} does not exist. Mount the share, or check the container's volume for this path"
        ),
        FolderReason::Marker => format!(
            "{dir} has no {MARKER_FILE} file. If this is the right folder, run \
             `putio-sync folder confirm` or choose Use this folder on the Status page; if \
             not, mount the share"
        ),
        FolderReason::Unwritable => format!(
            "{dir} cannot be written to. Check its permissions, or whether the disk is \
             mounted read-only"
        ),
        FolderReason::Timeout => format!(
            "{dir} did not answer within {} seconds. The share is not responding; check \
             the NAS or the network",
            PROBE_TIMEOUT.as_secs()
        ),
    };
    format!("Downloads and Put.io deletes are held: the download folder is not available. {fix}")
}

/// Write [`MARKER_FILE`] into `dir` when it is missing there and one of the `recorded`
/// download paths (under `dir`) is a file on disk. `true` when it wrote the marker.
pub fn adopt_marker(dir: &Path, recorded: &[String]) -> bool {
    if !dir.is_dir() || dir.join(MARKER_FILE).exists() {
        return false;
    }
    let holds_one = recorded.iter().any(|p| {
        let path = Path::new(p);
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            dir.join(path)
        };
        path.starts_with(dir) && path.is_file()
    });
    holds_one && putio_sync_core::setup::write_folder_marker(dir).is_ok()
}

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

    fn gates(dir: &Path, require_marker: bool) -> Arc<Gates> {
        Arc::new(Gates::new(
            crate::gates::Rules {
                dir: dir.to_path_buf(),
                require_marker,
                ..Default::default()
            },
            Arc::new(|_: &Path| None),
        ))
    }

    /// The folder events for `dir` received so far
    fn folder_events(
        rx: &mut tokio::sync::broadcast::Receiver<Arc<events::Event>>,
        dir: &Path,
    ) -> Vec<String> {
        let path = dir.display().to_string();
        let mut out = Vec::new();
        while let Ok(event) = rx.try_recv() {
            match &event.payload {
                Payload::DownloadFolderUnavailable(e) if e.path == path => {
                    out.push(format!("unavailable:{}", e.reason.as_str()))
                }
                Payload::DownloadFolderBack(e) if e.path == path => out.push("back".into()),
                _ => {}
            }
        }
        out
    }

    #[tokio::test]
    async fn a_hold_is_announced_once_and_its_end_once() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("downloads");
        let guard = FolderGuard::new(gates(&dir, false), None);
        let mut rx = events::subscribe();

        assert_eq!(guard.ensure_probed().await, Some(FolderReason::Missing));
        for _ in 0..3 {
            assert_eq!(guard.probe_now().await, Some(FolderReason::Missing));
        }
        std::fs::create_dir(&dir).unwrap();
        assert_eq!(guard.probe_now().await, None);
        assert_eq!(guard.probe_now().await, None);
        assert_eq!(
            folder_events(&mut rx, &dir),
            vec!["unavailable:missing".to_string(), "back".to_string()]
        );
        assert!(guard.gates.folder().probed);
    }

    #[tokio::test]
    async fn nothing_is_held_before_the_first_probe() {
        let tmp = tempfile::tempdir().unwrap();
        let guard = FolderGuard::new(gates(&tmp.path().join("nope"), false), None);
        assert!(!guard.gates.folder().probed);
        assert_eq!(guard.gates.folder().reason, None);
    }

    async fn database(tmp: &Path) -> Arc<Database> {
        Arc::new(Database::new(tmp.join("db.sqlite")).await.unwrap())
    }

    #[tokio::test]
    async fn a_folder_holding_an_earlier_download_is_adopted() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("downloads");
        std::fs::create_dir_all(dir.join("Movies")).unwrap();
        let film = dir.join("Movies/film.mkv");
        std::fs::write(&film, b"x").unwrap();
        let db = database(tmp.path()).await;
        db.downloads()
            .insert(
                7,
                "film.mkv",
                1,
                &film.display().to_string(),
                putio_sync_db::models::DownloadStatus::Completed,
            )
            .await
            .unwrap();

        let guard = FolderGuard::new(gates(&dir, true), Some(db));
        assert_eq!(guard.probe_now().await, None);
        assert!(dir.join(MARKER_FILE).is_file());
    }

    #[tokio::test]
    async fn an_empty_folder_or_one_whose_downloads_are_gone_is_held() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("downloads");
        std::fs::create_dir(&dir).unwrap();
        let db = database(tmp.path()).await;

        // No downloads recorded
        let guard = FolderGuard::new(gates(&dir, true), Some(db.clone()));
        assert_eq!(guard.probe_now().await, Some(FolderReason::Marker));

        // Recorded, but not on this disk (the share that holds them is not mounted)
        db.downloads()
            .insert(
                7,
                "film.mkv",
                1,
                &dir.join("film.mkv").display().to_string(),
                putio_sync_db::models::DownloadStatus::Completed,
            )
            .await
            .unwrap();
        let guard = FolderGuard::new(gates(&dir, true), Some(db));
        assert_eq!(guard.probe_now().await, Some(FolderReason::Marker));
        assert!(!dir.join(MARKER_FILE).exists());
    }

    #[test]
    fn adoption_looks_only_under_the_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("downloads");
        std::fs::create_dir(&dir).unwrap();
        let elsewhere = tmp.path().join("other.mkv");
        std::fs::write(&elsewhere, b"x").unwrap();
        assert!(!adopt_marker(&dir, &[elsewhere.display().to_string()]));
        assert!(!adopt_marker(&tmp.path().join("gone"), &["a".into()]));
        std::fs::write(dir.join("a.mkv"), b"x").unwrap();
        assert!(adopt_marker(&dir, &["a.mkv".into()]));
        assert!(dir.join(MARKER_FILE).is_file());
    }

    #[tokio::test]
    async fn a_stuck_probe_is_not_run_twice() {
        let tmp = tempfile::tempdir().unwrap();
        let guard =
            FolderGuard::with_timeout(gates(tmp.path(), false), None, Duration::from_millis(50));
        let started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = started.clone();
        let stuck = guard
            .blocking(move || {
                count.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(400));
            })
            .await;
        assert_eq!(stuck, Err(FolderReason::Timeout));
        // Still stuck: no second thread, the folder counts as timed out
        let count = started.clone();
        let again = guard
            .blocking(move || {
                count.fetch_add(1, Ordering::SeqCst);
            })
            .await;
        assert_eq!(again, Err(FolderReason::Timeout));
        assert_eq!(guard.probe_now().await, Some(FolderReason::Timeout));
        assert_eq!(started.load(Ordering::SeqCst), 1);
        // Once it ends, probes run again
        // The stuck thread ends on its own; a busy machine may take a while to notice
        let until = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            if guard.probe_now().await.is_none() {
                break;
            }
            assert!(
                std::time::Instant::now() < until,
                "probes did not run again"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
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
