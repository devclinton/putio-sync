//! The stalled-transfer policy (feature 074, step 2): after a fresh check, a transfer
//! stalled past `give_up_after_days` is handed back to its arr, re-added, cancelled or
//! only announced, once per stall.

use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use putio_sync_client::models::Transfer;
use putio_sync_client::{
    AccountInfo, Capabilities, ClientError, ClientResult, FileEntry, FilesListResponse,
    NewTransfer, Provider, Readded, RemoteId,
};
use putio_sync_core::config::{ArrStalled, StalledAction};
use putio_sync_core::events::{self, Payload, TransferGivenUp};
use putio_sync_core::stall::BoxFuture;
use putio_sync_core::stall::{
    decide, Decision, Fallback, Owner, StallPolicy, StallTracker, StalledOwner,
};
use putio_sync_daemon::daemon::check_and_give_up;
use putio_sync_daemon::give_up::GiveUpSettings;
use putio_sync_daemon::{DaemonConfig, PutioDaemon};

const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(86_400);
const HASH: &str = "0123456789abcdef0123456789abcdef01234567";

/// The events bus and the counters are global: one test at a time
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn start() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

fn transfer(id: i64, downloaded: i64, magnet: bool) -> Transfer {
    let magnet = magnet.then(|| format!("magnet:?xt=urn:btih:{HASH}&dn=t{id}"));
    serde_json::from_value(serde_json::json!({
        "id": id, "name": format!("Show.S01E0{id}"), "status": "DOWNLOADING",
        "downloaded": downloaded, "availability": 0, "peers_sending_to_us": 0,
        "created_at": "2026-10-26T10:00:00Z", "save_parent_id": 0,
        "estimated_time": null, "seconds_seeding": null, "error_message": null,
        "finished_at": null, "file_id": null, "magneturi": magnet
    }))
    .unwrap()
}

/// What a scripted provider call does
#[derive(Clone, Copy)]
enum Answer {
    Ok,
    Refuse,
    Network,
}

fn error(answer: Answer) -> ClientError {
    match answer {
        Answer::Ok => unreachable!(),
        Answer::Refuse => ClientError::Refused("the add was refused".into()),
        Answer::Network => ClientError::ApiError("API error (503 Service Unavailable)".into()),
    }
}

/// A provider that records cancels and re-adds and answers as scripted
struct Cloud {
    caps: Capabilities,
    cancels: Mutex<Vec<RemoteId>>,
    readds: Mutex<Vec<RemoteId>>,
    cancel_answers: Mutex<VecDeque<Answer>>,
    readd_answers: Mutex<VecDeque<Answer>>,
    /// The id the next re-add makes
    next_id: Mutex<i64>,
}

impl Cloud {
    fn new(readd: bool) -> Self {
        Self {
            caps: Capabilities {
                readd,
                ..Capabilities::default()
            },
            cancels: Mutex::default(),
            readds: Mutex::default(),
            cancel_answers: Mutex::default(),
            readd_answers: Mutex::default(),
            next_id: Mutex::new(100),
        }
    }
    fn writes(&self) -> usize {
        self.cancels.lock().unwrap().len() + self.readds.lock().unwrap().len()
    }
}

impl Provider for Cloud {
    fn name(&self) -> &'static str {
        "putio"
    }
    fn capabilities(&self) -> Capabilities {
        self.caps
    }
    fn account(&self) -> BoxFuture<'_, ClientResult<AccountInfo>> {
        Box::pin(async { Err(ClientError::InternalError("unused".into())) })
    }
    fn add_transfer<'a>(&'a self, _: NewTransfer<'a>) -> BoxFuture<'a, ClientResult<Transfer>> {
        Box::pin(async { Err(ClientError::InternalError("unused".into())) })
    }
    fn list_transfers(&self) -> BoxFuture<'_, ClientResult<Vec<Transfer>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn transfer(&self, _: RemoteId) -> BoxFuture<'_, ClientResult<Transfer>> {
        Box::pin(async { Err(ClientError::InternalError("unused".into())) })
    }
    fn cancel_transfers(&self, ids: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        Box::pin(async move {
            let answer = self.cancel_answers.lock().unwrap().pop_front();
            match answer.unwrap_or(Answer::Ok) {
                Answer::Ok => {
                    self.cancels.lock().unwrap().extend(ids);
                    Ok(())
                }
                other => Err(error(other)),
            }
        })
    }
    fn readd(&self, id: RemoteId) -> BoxFuture<'_, ClientResult<Readded>> {
        Box::pin(async move {
            let answer = self.readd_answers.lock().unwrap().pop_front();
            match answer.unwrap_or(Answer::Ok) {
                Answer::Ok => {
                    self.readds.lock().unwrap().push(id.clone());
                    let mut next = self.next_id.lock().unwrap();
                    *next += 1;
                    Ok(Readded {
                        old_id: id,
                        transfer: transfer(*next, 0, true),
                    })
                }
                other => Err(error(other)),
            }
        })
    }
    fn list_files(&self, _: RemoteId) -> BoxFuture<'_, ClientResult<FilesListResponse>> {
        Box::pin(async { Err(ClientError::InternalError("unused".into())) })
    }
    fn file(&self, _: RemoteId) -> BoxFuture<'_, ClientResult<FileEntry>> {
        Box::pin(async { Err(ClientError::InternalError("unused".into())) })
    }
    fn download_link(&self, _: RemoteId) -> BoxFuture<'_, ClientResult<String>> {
        Box::pin(async { Err(ClientError::InternalError("unused".into())) })
    }
    fn download_request(&self, _: &str) -> ClientResult<reqwest::RequestBuilder> {
        Err(ClientError::InternalError("unused".into()))
    }
    fn download_client(&self) -> &reqwest::Client {
        unimplemented!("no downloads here")
    }
    fn delete_files(&self, _: Vec<RemoteId>) -> BoxFuture<'_, ClientResult<()>> {
        Box::pin(async { Err(ClientError::InternalError("files are never deleted".into())) })
    }
}

/// An arr service that owns some transfers
#[derive(Default)]
struct Arr {
    owns: BTreeMap<i64, String>,
    gave_up: Mutex<Vec<(RemoteId, String)>>,
}

impl StalledOwner for Arr {
    fn owner<'a>(&'a self, id: &'a RemoteId) -> BoxFuture<'a, Option<Owner>> {
        Box::pin(async move {
            self.owns
                .iter()
                .find(|(n, _)| *id == **n)
                .map(|(_, category)| Owner {
                    category: category.clone(),
                })
        })
    }
    fn give_up<'a>(
        &'a self,
        id: &'a RemoteId,
        message: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move {
            self.gave_up
                .lock()
                .unwrap()
                .push((id.clone(), message.to_string()));
            Ok(())
        })
    }
}

fn settings(action: StalledAction) -> GiveUpSettings {
    GiveUpSettings {
        policy: StallPolicy {
            give_up_after: Some(7 * DAY),
            action,
            max_readds: 1,
        },
        arr: BTreeMap::new(),
    }
}

fn tracker() -> StallTracker {
    StallTracker::new(6 * HOUR)
}

/// The `transfer.given_up` events sent since `rx` was made
fn given_up(rx: &mut tokio::sync::broadcast::Receiver<Arc<events::Event>>) -> Vec<TransferGivenUp> {
    let mut out = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let Payload::TransferGivenUp(g) = &event.payload {
            out.push(g.clone());
        }
    }
    out
}

/// `putio_sync_transfers_given_up_total{action}` now
fn counted(action: &str) -> u64 {
    let wanted = format!("putio_sync_transfers_given_up_total{{action=\"{action}\"}} ");
    putio_sync_telemetry::global()
        .encode()
        .lines()
        .find_map(|l| l.strip_prefix(&wanted).map(|n| n.trim().parse().unwrap()))
        .unwrap_or(0)
}

async fn check(
    cloud: &Cloud,
    list: &[Transfer],
    tracker: &StallTracker,
    owner: Option<&Arr>,
    settings: &GiveUpSettings,
    at: SystemTime,
) {
    let owner = owner.map(|o| o as &dyn StalledOwner);
    check_and_give_up(cloud, list, tracker, None, owner, settings, at).await;
}

fn action(tracker: &StallTracker, id: i64) -> Option<String> {
    tracker.row(&RemoteId::from(id)).and_then(|r| r.action)
}

#[tokio::test]
async fn an_arr_grab_is_handed_back_once() {
    let _serial = SERIAL.lock().await;
    let mut rx = events::subscribe();
    let before = counted("arr_failed");
    let cloud = Cloud::new(true);
    let arr = Arr {
        owns: BTreeMap::from([(1, "tv".to_string())]),
        ..Arr::default()
    };
    let tracker = tracker();
    let settings = settings(StalledAction::Notify);
    let list = [transfer(1, 970, true)];

    check(&cloud, &list, &tracker, Some(&arr), &settings, start()).await;
    check(
        &cloud,
        &list,
        &tracker,
        Some(&arr),
        &settings,
        start() + 6 * DAY,
    )
    .await;
    assert!(
        arr.gave_up.lock().unwrap().is_empty(),
        "not yet past give-up"
    );

    check(
        &cloud,
        &list,
        &tracker,
        Some(&arr),
        &settings,
        start() + 8 * DAY,
    )
    .await;
    let gave_up = arr.gave_up.lock().unwrap().clone();
    assert_eq!(gave_up.len(), 1);
    assert_eq!(gave_up[0].0, RemoteId::from(1));
    assert_eq!(gave_up[0].1, "stalled (availability 0%) for 8 d");
    assert_eq!(action(&tracker, 1).as_deref(), Some("arr_failed"));
    assert_eq!(cloud.writes(), 0, "the arr service cancels, not the daemon");

    let sent = given_up(&mut rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].action, "arr_failed");
    assert_eq!(sent[0].arr_category.as_deref(), Some("tv"));
    assert_eq!(sent[0].name, "Show.S01E01");
    assert_eq!(sent[0].stalled_for_secs, 8 * 86_400);
    assert_eq!(counted("arr_failed"), before + 1);

    // The next check finds the action done
    check(
        &cloud,
        &list,
        &tracker,
        Some(&arr),
        &settings,
        start() + 8 * DAY + HOUR,
    )
    .await;
    assert_eq!(arr.gave_up.lock().unwrap().len(), 1);
    assert!(given_up(&mut rx).is_empty());
}

#[tokio::test]
async fn an_arr_category_set_to_notify_is_left_alone() {
    let _serial = SERIAL.lock().await;
    let mut rx = events::subscribe();
    let cloud = Cloud::new(true);
    let arr = Arr {
        owns: BTreeMap::from([(2, "tv".to_string())]),
        ..Arr::default()
    };
    let tracker = tracker();
    let mut settings = settings(StalledAction::Cancel);
    settings.arr.insert("tv".into(), ArrStalled::Notify);
    let list = [transfer(2, 5, true)];

    check(&cloud, &list, &tracker, Some(&arr), &settings, start()).await;
    check(
        &cloud,
        &list,
        &tracker,
        Some(&arr),
        &settings,
        start() + 8 * DAY,
    )
    .await;
    assert!(arr.gave_up.lock().unwrap().is_empty());
    assert_eq!(cloud.writes(), 0);
    assert_eq!(action(&tracker, 2).as_deref(), Some("notified"));
    let sent = given_up(&mut rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].action, "notified");
    assert_eq!(sent[0].arr_category, None, "no item was failed");
}

#[tokio::test]
async fn a_readd_runs_once_then_only_notifies() {
    let _serial = SERIAL.lock().await;
    let mut rx = events::subscribe();
    let before = counted("readded");
    let cloud = Cloud::new(true);
    let tracker = tracker();
    let settings = settings(StalledAction::Readd);
    let old = [transfer(3, 40, true)];

    check(&cloud, &old, &tracker, None, &settings, start()).await;
    check(&cloud, &old, &tracker, None, &settings, start() + 8 * DAY).await;
    assert_eq!(*cloud.readds.lock().unwrap(), vec![RemoteId::from(3)]);
    assert_eq!(action(&tracker, 3).as_deref(), Some("readded"));
    let new = tracker
        .row(&RemoteId::from(101))
        .expect("the new transfer is tracked");
    assert_eq!(new.readds, 1);
    assert!(!new.stalled);
    assert_eq!(new.hash.as_deref(), Some(HASH));
    let sent = given_up(&mut rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].action, "readded");
    assert_eq!(sent[0].new_transfer_id, Some(RemoteId::from(101)));
    assert_eq!(counted("readded"), before + 1);

    // The new transfer freezes too: re-add has run out
    let t1 = start() + 8 * DAY;
    let new_list = [transfer(101, 0, true)];
    check(&cloud, &new_list, &tracker, None, &settings, t1 + HOUR).await;
    check(&cloud, &new_list, &tracker, None, &settings, t1 + 7 * HOUR).await;
    let row = tracker.row(&RemoteId::from(101)).unwrap();
    let plan = match decide(
        &row,
        &settings.policy,
        None,
        ArrStalled::HandBack,
        &cloud.caps,
        t1 + 7 * HOUR,
    ) {
        Decision::Wait { plan, .. } => plan,
        other => panic!("expected a wait, got {other:?}"),
    };
    assert_eq!(plan.fallback, Some(Fallback::MaxReadds));
    check(&cloud, &new_list, &tracker, None, &settings, t1 + 8 * DAY).await;
    assert_eq!(cloud.readds.lock().unwrap().len(), 1, "no second re-add");
    assert_eq!(action(&tracker, 101).as_deref(), Some("notified"));
    assert_eq!(given_up(&mut rx).len(), 1);
}

#[tokio::test]
async fn readd_without_a_magnet_only_notifies() {
    let _serial = SERIAL.lock().await;
    let cloud = Cloud::new(true);
    let tracker = tracker();
    let settings = settings(StalledAction::Readd);
    let list = [transfer(4, 1, false)];
    check(&cloud, &list, &tracker, None, &settings, start()).await;
    check(&cloud, &list, &tracker, None, &settings, start() + 6 * DAY).await;
    let row = tracker.row(&RemoteId::from(4)).unwrap();
    match decide(
        &row,
        &settings.policy,
        None,
        ArrStalled::HandBack,
        &cloud.caps,
        start() + 6 * DAY,
    ) {
        Decision::Wait { plan, .. } => assert_eq!(plan.fallback, Some(Fallback::NoMagnet)),
        other => panic!("expected a wait, got {other:?}"),
    }
    check(&cloud, &list, &tracker, None, &settings, start() + 8 * DAY).await;
    assert_eq!(cloud.writes(), 0);
    assert_eq!(action(&tracker, 4).as_deref(), Some("notified"));
}

#[tokio::test]
async fn a_provider_without_readd_only_notifies() {
    let _serial = SERIAL.lock().await;
    let cloud = Cloud::new(false);
    let tracker = tracker();
    let settings = settings(StalledAction::Readd);
    let list = [transfer(5, 1, true)];
    check(&cloud, &list, &tracker, None, &settings, start()).await;
    check(&cloud, &list, &tracker, None, &settings, start() + 6 * DAY).await;
    let row = tracker.row(&RemoteId::from(5)).unwrap();
    match decide(
        &row,
        &settings.policy,
        None,
        ArrStalled::HandBack,
        &cloud.caps,
        start() + 6 * DAY,
    ) {
        Decision::Wait { plan, .. } => assert_eq!(plan.fallback, Some(Fallback::ProviderCannot)),
        other => panic!("expected a wait, got {other:?}"),
    }
    check(&cloud, &list, &tracker, None, &settings, start() + 8 * DAY).await;
    assert_eq!(cloud.writes(), 0);
    assert_eq!(action(&tracker, 5).as_deref(), Some("notified"));
}

#[tokio::test]
async fn a_refused_readd_is_recorded_with_the_magnet() {
    let _serial = SERIAL.lock().await;
    let mut rx = events::subscribe();
    let before = counted("failed");
    let cloud = Cloud::new(true);
    cloud
        .readd_answers
        .lock()
        .unwrap()
        .push_back(Answer::Refuse);
    let tracker = tracker();
    let settings = settings(StalledAction::Readd);
    let list = [transfer(6, 1, true)];
    check(&cloud, &list, &tracker, None, &settings, start()).await;
    check(&cloud, &list, &tracker, None, &settings, start() + 8 * DAY).await;
    assert_eq!(action(&tracker, 6).as_deref(), Some("failed:readd"));
    let sent = given_up(&mut rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].action, "readded");
    let error = sent[0].error.as_deref().unwrap();
    assert!(
        error.contains(&format!("magnet:?xt=urn:btih:{HASH}")),
        "{error}"
    );
    assert_eq!(counted("failed"), before + 1);
    // Not tried again
    check(&cloud, &list, &tracker, None, &settings, start() + 9 * DAY).await;
    assert!(given_up(&mut rx).is_empty());
}

#[tokio::test]
async fn cancel_cancels_once() {
    let _serial = SERIAL.lock().await;
    let mut rx = events::subscribe();
    let cloud = Cloud::new(true);
    let tracker = tracker();
    let settings = settings(StalledAction::Cancel);
    let list = [transfer(7, 1, true)];
    check(&cloud, &list, &tracker, None, &settings, start()).await;
    check(&cloud, &list, &tracker, None, &settings, start() + 8 * DAY).await;
    check(&cloud, &list, &tracker, None, &settings, start() + 9 * DAY).await;
    assert_eq!(*cloud.cancels.lock().unwrap(), vec![RemoteId::from(7)]);
    assert_eq!(action(&tracker, 7).as_deref(), Some("cancelled"));
    assert_eq!(given_up(&mut rx).len(), 1);
}

#[tokio::test]
async fn notify_writes_nothing_and_sends_one_event() {
    let _serial = SERIAL.lock().await;
    let mut rx = events::subscribe();
    let cloud = Cloud::new(true);
    let tracker = tracker();
    let settings = settings(StalledAction::Notify);
    let list = [transfer(8, 1, true)];
    check(&cloud, &list, &tracker, None, &settings, start()).await;
    check(&cloud, &list, &tracker, None, &settings, start() + 8 * DAY).await;
    check(&cloud, &list, &tracker, None, &settings, start() + 9 * DAY).await;
    assert_eq!(cloud.writes(), 0);
    assert_eq!(action(&tracker, 8).as_deref(), Some("notified"));
    assert_eq!(given_up(&mut rx).len(), 1);
}

#[tokio::test]
async fn give_up_after_zero_only_detects() {
    let _serial = SERIAL.lock().await;
    let mut rx = events::subscribe();
    let cloud = Cloud::new(true);
    let tracker = tracker();
    let mut settings = settings(StalledAction::Cancel);
    settings.policy.give_up_after = None;
    let list = [transfer(9, 1, true)];
    check(&cloud, &list, &tracker, None, &settings, start()).await;
    check(&cloud, &list, &tracker, None, &settings, start() + 30 * DAY).await;
    assert!(tracker.row(&RemoteId::from(9)).unwrap().stalled);
    assert_eq!(cloud.writes(), 0);
    assert_eq!(action(&tracker, 9), None);
    assert!(given_up(&mut rx).is_empty());
}

#[tokio::test]
async fn a_network_error_is_retried_at_the_next_check() {
    let _serial = SERIAL.lock().await;
    let mut rx = events::subscribe();
    let cloud = Cloud::new(true);
    cloud
        .cancel_answers
        .lock()
        .unwrap()
        .push_back(Answer::Network);
    let tracker = tracker();
    let settings = settings(StalledAction::Cancel);
    let list = [transfer(10, 1, true)];
    check(&cloud, &list, &tracker, None, &settings, start()).await;
    check(&cloud, &list, &tracker, None, &settings, start() + 8 * DAY).await;
    assert_eq!(action(&tracker, 10), None);
    assert!(given_up(&mut rx).is_empty());
    check(
        &cloud,
        &list,
        &tracker,
        None,
        &settings,
        start() + 8 * DAY + HOUR,
    )
    .await;
    assert_eq!(*cloud.cancels.lock().unwrap(), vec![RemoteId::from(10)]);
    assert_eq!(action(&tracker, 10).as_deref(), Some("cancelled"));
    assert_eq!(given_up(&mut rx).len(), 1);
}

/// Names, sizes and modification times of every file below `dir`
fn snapshot(dir: &Path) -> Vec<(String, u64, SystemTime)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(d).unwrap() {
            let entry = entry.unwrap();
            let meta = entry.metadata().unwrap();
            if meta.is_dir() {
                stack.push(entry.path());
            }
            out.push((
                entry.path().display().to_string(),
                meta.len(),
                meta.modified().unwrap(),
            ));
        }
    }
    out.sort();
    out
}

#[tokio::test]
async fn no_action_touches_local_files() {
    let _serial = SERIAL.lock().await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("Show")).unwrap();
    std::fs::File::create(dir.path().join("Show/part.mkv"))
        .unwrap()
        .write_all(b"partial")
        .unwrap();
    let arr = Arr {
        owns: BTreeMap::from([(11, "tv".to_string())]),
        ..Arr::default()
    };
    for (n, action) in [
        StalledAction::Notify,
        StalledAction::Readd,
        StalledAction::Cancel,
        StalledAction::Notify,
    ]
    .into_iter()
    .enumerate()
    {
        let before = snapshot(dir.path());
        let cloud = Cloud::new(true);
        let tracker = tracker();
        let settings = settings(action);
        // The last round is the arr hand-back
        let id = if n == 3 { 11 } else { 12 + n as i64 };
        let list = [transfer(id, 1, true)];
        check(&cloud, &list, &tracker, Some(&arr), &settings, start()).await;
        check(
            &cloud,
            &list,
            &tracker,
            Some(&arr),
            &settings,
            start() + 8 * DAY,
        )
        .await;
        assert!(action_ran(&tracker, id), "round {n}");
        assert_eq!(
            snapshot(dir.path()),
            before,
            "round {n} touched a local file"
        );
    }
}

fn action_ran(tracker: &StallTracker, id: i64) -> bool {
    tracker
        .row(&RemoteId::from(id))
        .is_some_and(|r| r.action.is_some())
}

/// Log lines at WARN and above, captured from the current thread
#[derive(Clone, Default)]
struct Logs(Arc<Mutex<Vec<u8>>>);

impl Logs {
    fn warns(&self, message: &str) -> usize {
        let text = String::from_utf8(self.0.lock().unwrap().clone()).unwrap();
        text.lines()
            .filter(|l| l.contains("WARN") && l.contains(message))
            .count()
    }
}

impl Write for Logs {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

async fn daemon(dir: &tempfile::TempDir) -> PutioDaemon {
    let mut daemon = PutioDaemon::new(DaemonConfig {
        oauth_token: "t".to_string(),
        database_path: Some(dir.path().join(".putiosync.db")),
        stall_threshold: 6 * HOUR,
        ..DaemonConfig::default()
    });
    daemon.initialize().await.unwrap();
    daemon
}

#[tokio::test]
async fn a_stall_logs_one_warning_of_each_kind() {
    let _serial = SERIAL.lock().await;
    let logs = Logs::default();
    let writer = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let dir = tempfile::tempdir().unwrap();
    let settings = settings(StalledAction::Notify);
    let cloud = Cloud::new(true);
    let list = [transfer(20, 1, true)];
    {
        let first = daemon(&dir).await;
        let tracker = first.stall_tracker();
        let db = first.get_database().unwrap();
        for n in 0..10u32 {
            let at = start() + n * DAY;
            check_and_give_up(&cloud, &list, &tracker, Some(&db), None, &settings, at).await;
        }
    }
    assert_eq!(logs.warns("Transfer stalled"), 1);
    assert_eq!(logs.warns("Stalled transfer given up"), 1);

    // A restart on the same database: nothing new to say
    let second = daemon(&dir).await;
    let tracker = second.stall_tracker();
    let db = second.get_database().unwrap();
    for n in 10..13u32 {
        let at = start() + n * DAY;
        check_and_give_up(&cloud, &list, &tracker, Some(&db), None, &settings, at).await;
    }
    assert_eq!(logs.warns("Transfer stalled"), 1);
    assert_eq!(logs.warns("Stalled transfer given up"), 1);
}
