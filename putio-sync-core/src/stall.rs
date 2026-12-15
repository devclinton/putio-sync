//! Stalled Put.io transfer detection (feature 007).
//!
//! The daemon feeds every transfer list it fetches to a [`StallTracker`], which remembers per
//! downloading transfer when its byte count last changed. A transfer whose bytes have not
//! moved for the threshold is stalled. The API reads the verdicts to badge the Transfers
//! page.
//!
//! The daemon keeps the records across restarts (feature 074): it seeds the tracker with
//! [`StallTracker::restore`] at start, and after each fresh list writes what
//! [`StallTracker::drain_changes`] returns. A restored stall keeps its start time, and is
//! not announced again.
//!
//! A transfer that becomes stalled sends one `transfer.stuck` event (feature 030); it
//! sends another only after it moves and stalls again.

mod policy;

pub use policy::{
    decide, Action, BoxFuture, Decision, Fallback, Owner, Plan, StallPolicy, StalledOwner,
};

use crate::events::{self, Payload, TransferStuck};
use putio_sync_client::{RemoteId, Transfer};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// Why a stalled transfer is probably stuck, most telling first
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StallReason {
    /// No peer in the swarm has a complete copy (availability below 100%)
    Availability(u8),
    /// Nobody is sending data
    NoPeers,
    /// Peers are there but no bytes arrive
    NoProgress,
}

impl StallReason {
    /// Short text for the UI: `availability 92%`, `no peers` or `no progress`
    pub fn label(&self) -> String {
        match self {
            StallReason::Availability(pct) => format!("availability {}%", pct),
            StallReason::NoPeers => "no peers".to_string(),
            StallReason::NoProgress => "no progress".to_string(),
        }
    }

    /// How the reason is stored: `availability:NN`, `no_peers` or `no_progress`
    pub fn code(&self) -> String {
        match self {
            StallReason::Availability(pct) => format!("availability:{}", pct),
            StallReason::NoPeers => "no_peers".to_string(),
            StallReason::NoProgress => "no_progress".to_string(),
        }
    }

    /// The reason a [`code`](Self::code) names; `None` for anything else
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "no_peers" => Some(StallReason::NoPeers),
            "no_progress" => Some(StallReason::NoProgress),
            _ => code
                .strip_prefix("availability:")
                .and_then(|pct| pct.parse::<u8>().ok())
                .filter(|pct| *pct < 100)
                .map(StallReason::Availability),
        }
    }

    fn of(transfer: &Transfer) -> Self {
        if let Some(pct) = transfer.availability.filter(|pct| *pct < 100) {
            return StallReason::Availability(pct.clamp(0, 99) as u8);
        }
        if transfer.peers_sending_to_us == Some(0) {
            return StallReason::NoPeers;
        }
        StallReason::NoProgress
    }
}

/// A stalled transfer's verdict
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stall {
    /// When the transfer last made progress
    pub since: SystemTime,
    /// Most likely cause
    pub reason: StallReason,
}

/// A watched transfer as kept across restarts (feature 074): one row of the
/// `transfer_stalls` table. Times are Unix seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StallRow {
    /// The provider's transfer id
    pub transfer_id: RemoteId,
    /// The torrent's info hash from its magnet, lower case
    pub hash: Option<String>,
    /// Bytes at `changed_at`
    pub downloaded: i64,
    /// When the bytes last moved: the stall's start
    pub changed_at: i64,
    /// Past the threshold
    pub stalled: bool,
    /// [`StallReason::code`], while stalled
    pub reason: Option<String>,
    /// Re-adds already done for this torrent
    pub readds: u32,
    /// The user exempted this transfer from the policy
    pub keep_waiting: bool,
    /// The policy action taken for this stall
    pub action: Option<String>,
    /// When `action` ran
    pub acted_at: Option<i64>,
}

/// What to write after an [`observe`](StallTracker::observe)
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StallChange {
    /// Write this row
    Upsert(StallRow),
    /// The transfer finished, left the list or stopped downloading
    Delete(RemoteId),
}

#[derive(Debug)]
struct Record {
    downloaded: i64,
    changed_at: SystemTime,
    stall: Option<Stall>,
    hash: Option<String>,
    readds: u32,
    keep_waiting: bool,
    action: Option<String>,
    acted_at: Option<i64>,
}

impl Record {
    fn new(downloaded: i64, changed_at: SystemTime, hash: Option<String>) -> Self {
        Self {
            downloaded,
            changed_at,
            stall: None,
            hash,
            readds: 0,
            keep_waiting: false,
            action: None,
            acted_at: None,
        }
    }

    fn row(&self, transfer_id: &RemoteId) -> StallRow {
        StallRow {
            transfer_id: transfer_id.clone(),
            hash: self.hash.clone(),
            downloaded: self.downloaded,
            changed_at: unix_secs(self.changed_at),
            stalled: self.stall.is_some(),
            reason: self.stall.map(|s| s.reason.code()),
            readds: self.readds,
            keep_waiting: self.keep_waiting,
            action: self.action.clone(),
            acted_at: self.acted_at,
        }
    }

    fn from_row(row: StallRow) -> Self {
        let changed_at = from_unix_secs(row.changed_at);
        let stall = row.stalled.then(|| Stall {
            since: changed_at,
            reason: row
                .reason
                .as_deref()
                .and_then(StallReason::from_code)
                .unwrap_or(StallReason::NoProgress),
        });
        Self {
            downloaded: row.downloaded,
            changed_at,
            stall,
            hash: row.hash,
            readds: row.readds,
            keep_waiting: row.keep_waiting,
            action: row.action,
            acted_at: row.acted_at,
        }
    }
}

/// The records, and which of them changed since the last [`StallTracker::drain_changes`]
#[derive(Debug, Default)]
struct State {
    records: HashMap<RemoteId, Record>,
    /// Records to write
    dirty: HashSet<RemoteId>,
    /// Records to delete
    gone: HashSet<RemoteId>,
}

fn unix_secs(time: SystemTime) -> i64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn from_unix_secs(secs: i64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(secs.max(0) as u64)
}

/// The info hash a transfer's magnet names, lower case hex
fn hash_of(transfer: &Transfer) -> Option<String> {
    transfer
        .magnet()
        .and_then(putio_sync_client::models::magnet_hash)
}

/// Remembers per downloading transfer when its byte count last changed
#[derive(Debug)]
pub struct StallTracker {
    /// Whole seconds; changed live by [`StallTracker::set_threshold`]
    threshold_secs: std::sync::atomic::AtomicU64,
    state: Mutex<State>,
    /// Stalled transfers already announced at warn level; dropped once a transfer is no
    /// longer stalled or has left the list
    announced: Mutex<std::collections::HashSet<RemoteId>>,
}

impl Default for StallTracker {
    /// The default 6 h threshold
    fn default() -> Self {
        Self::new(Duration::from_secs(6 * 3600))
    }
}

impl StallTracker {
    /// A tracker that calls a transfer stalled after `threshold` without new bytes
    pub fn new(threshold: Duration) -> Self {
        Self {
            threshold_secs: std::sync::atomic::AtomicU64::new(threshold.as_secs()),
            state: Mutex::new(State::default()),
            announced: Mutex::new(std::collections::HashSet::new()),
        }
    }

    /// The time without new bytes after which a transfer is stalled
    pub fn threshold(&self) -> Duration {
        Duration::from_secs(
            self.threshold_secs
                .load(std::sync::atomic::Ordering::Relaxed),
        )
    }

    /// Change the threshold; the next [`observe`](Self::observe) uses it
    pub fn set_threshold(&self, threshold: Duration) {
        self.threshold_secs
            .store(threshold.as_secs(), std::sync::atomic::Ordering::Relaxed);
    }

    /// Update from a full transfer list fetched at `now`; returns how many are stalled.
    /// Each transfer that has just become stalled sends `transfer.stuck`.
    ///
    /// Only transfers in the `DOWNLOADING` state that report `downloaded` are tracked;
    /// any other transfer, and any transfer missing from `transfers`, is forgotten.
    pub fn observe(&self, transfers: &[Transfer], now: SystemTime) -> usize {
        let mut stuck = Vec::new();
        let mut state = self.lock();
        let State {
            records,
            dirty,
            gone,
        } = &mut *state;
        let mut seen = HashMap::with_capacity(transfers.len());
        for transfer in transfers {
            let downloaded = match transfer.downloaded {
                Some(bytes) if transfer.status.eq_ignore_ascii_case("DOWNLOADING") => bytes,
                _ => continue,
            };
            let record = match records.remove(&transfer.id) {
                Some(mut record) if record.downloaded == downloaded => {
                    let still = now
                        .duration_since(record.changed_at)
                        .unwrap_or(Duration::ZERO);
                    let was_stalled = record.stall.is_some();
                    record.stall = (still >= self.threshold()).then(|| Stall {
                        since: record.changed_at,
                        reason: StallReason::of(transfer),
                    });
                    if let (false, Some(stall)) = (was_stalled, record.stall) {
                        stuck.push(stuck_event(transfer, stall));
                    }
                    if was_stalled != record.stall.is_some() {
                        dirty.insert(transfer.id.clone());
                    }
                    record
                }
                // Bytes moved: the clock starts again, and so does the policy. The
                // re-add count and Keep waiting stay with the transfer.
                Some(record) => {
                    dirty.insert(transfer.id.clone());
                    Record {
                        readds: record.readds,
                        keep_waiting: record.keep_waiting,
                        ..Record::new(downloaded, now, hash_of(transfer).or(record.hash))
                    }
                }
                None => {
                    dirty.insert(transfer.id.clone());
                    gone.remove(&transfer.id);
                    Record::new(downloaded, now, hash_of(transfer))
                }
            };
            seen.insert(transfer.id.clone(), record);
        }
        for id in records.keys() {
            dirty.remove(id);
            gone.insert(id.clone());
        }
        *records = seen;
        let stalled = records.values().filter(|r| r.stall.is_some()).count();
        self.announced
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|id| records.get(id).is_some_and(|r| r.stall.is_some()));
        drop(state);
        for event in stuck {
            events::emit(Payload::TransferStuck(event));
        }
        stalled
    }

    /// Seed the records kept from before a restart. A stalled one keeps its start time
    /// and counts as announced: it sends no `transfer.stuck` and logs no warning again.
    pub fn restore(&self, rows: Vec<StallRow>) {
        let mut state = self.lock();
        let mut announced = self.announced.lock().unwrap_or_else(|e| e.into_inner());
        for row in rows {
            let id = row.transfer_id.clone();
            let record = Record::from_row(row);
            if record.stall.is_some() {
                announced.insert(id.clone());
            }
            state.records.insert(id, record);
        }
    }

    /// The records to write or delete since the last call: new ones, those whose bytes
    /// moved, those that became or stopped being stalled, and those that are gone.
    /// Nothing, when the observations changed nothing.
    pub fn drain_changes(&self) -> Vec<StallChange> {
        let mut state = self.lock();
        let dirty = std::mem::take(&mut state.dirty);
        let gone = std::mem::take(&mut state.gone);
        let mut changes: Vec<StallChange> = gone.into_iter().map(StallChange::Delete).collect();
        changes.extend(dirty.iter().filter_map(|id| {
            state
                .records
                .get(id)
                .map(|r| StallChange::Upsert(r.row(id)))
        }));
        changes
    }

    /// The rows of the transfers stalled at the last [`observe`](Self::observe), for the
    /// policy step and the API
    pub fn stalled_rows(&self) -> Vec<StallRow> {
        let state = self.lock();
        let mut rows: Vec<StallRow> = state
            .records
            .iter()
            .filter(|(_, r)| r.stall.is_some())
            .map(|(id, r)| r.row(id))
            .collect();
        rows.sort_by_key(|a| a.changed_at);
        rows
    }

    /// The row of transfer `id`, if it is tracked
    pub fn row(&self, id: &RemoteId) -> Option<StallRow> {
        self.lock().records.get(id).map(|r| r.row(id))
    }

    /// Exempt transfer `id` from the policy, or end the exemption. `false` when the
    /// transfer is not stalled.
    pub fn set_keep_waiting(&self, id: &RemoteId, keep_waiting: bool) -> bool {
        let mut state = self.lock();
        let Some(record) = state.records.get_mut(id).filter(|r| r.stall.is_some()) else {
            return false;
        };
        if record.keep_waiting != keep_waiting {
            record.keep_waiting = keep_waiting;
            state.dirty.insert(id.clone());
        }
        true
    }

    /// Note that `action` (`readded`, `failed:readd`, ...) ran for transfer `id` at `at`,
    /// so the policy does not run again for this stall
    pub fn record_action(&self, id: &RemoteId, action: &str, at: SystemTime) {
        let mut state = self.lock();
        if let Some(record) = state.records.get_mut(id) {
            record.action = Some(action.to_string());
            record.acted_at = Some(unix_secs(at));
            state.dirty.insert(id.clone());
        }
    }

    /// Start tracking the transfer a re-add of `old_id` made, with the re-add counted, so
    /// the count carries over and its clock starts at `now`
    pub fn adopt_readd(&self, old_id: &RemoteId, new: &Transfer, now: SystemTime) {
        let mut state = self.lock();
        let (readds, hash) = state
            .records
            .get(old_id)
            .map(|r| (r.readds, r.hash.clone()))
            .unwrap_or((0, None));
        let record = Record {
            readds: readds + 1,
            ..Record::new(new.downloaded.unwrap_or(0), now, hash_of(new).or(hash))
        };
        state.records.insert(new.id.clone(), record);
        state.gone.remove(&new.id);
        state.dirty.insert(new.id.clone());
    }

    /// `true` the first time it is called for a stall of transfer `id`; `false` while
    /// the same stall goes on. Used to log a stall once, not on every poll.
    pub fn first_report(&self, id: impl Into<RemoteId>) -> bool {
        self.announced
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.into())
    }

    /// The verdict for transfer `id`, if it is stalled
    pub fn get(&self, id: impl Into<RemoteId>) -> Option<Stall> {
        self.lock().records.get(&id.into()).and_then(|r| r.stall)
    }

    /// Number of transfers stalled at the last [`observe`](Self::observe)
    pub fn stalled_count(&self) -> usize {
        self.lock()
            .records
            .values()
            .filter(|r| r.stall.is_some())
            .count()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        // A panic while holding the lock leaves plain data behind; keep using it
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn stuck_event(transfer: &Transfer, stall: Stall) -> TransferStuck {
    TransferStuck {
        transfer_id: transfer.id.clone(),
        name: transfer.name.clone(),
        reason: stall.reason.label(),
        stalled_since: stall.since.into(),
        size_bytes: transfer.size,
        percent_done: transfer.percent_done.unwrap_or(0).into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(3600);

    fn transfer(id: i64, status: &str, downloaded: i64) -> Transfer {
        serde_json::from_value(serde_json::json!({
            "id": id, "name": format!("t{}", id), "status": status,
            "downloaded": downloaded, "availability": 100, "peers_sending_to_us": 3,
            "created_at": "2026-10-26T10:00:00Z", "save_parent_id": 0,
            "estimated_time": null, "seconds_seeding": null, "error_message": null,
            "finished_at": null, "file_id": null
        }))
        .unwrap()
    }

    fn at(hours: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000) + HOUR * hours as u32
    }

    #[test]
    fn unchanged_bytes_for_the_threshold_is_stalled() {
        let tracker = StallTracker::new(6 * HOUR);
        let t = transfer(1, "DOWNLOADING", 970);
        assert_eq!(tracker.observe(std::slice::from_ref(&t), at(0)), 0);
        assert_eq!(tracker.observe(std::slice::from_ref(&t), at(5)), 0);
        assert_eq!(tracker.get(1), None);
        assert_eq!(tracker.observe(&[t], at(6)), 1);
        let stall = tracker.get(1).unwrap();
        assert_eq!(stall.since, at(0));
        assert_eq!(stall.reason, StallReason::NoProgress);
        assert_eq!(tracker.stalled_count(), 1);
    }

    #[test]
    fn a_new_threshold_applies_to_the_next_observation() {
        let tracker = StallTracker::new(6 * HOUR);
        let t = transfer(1, "DOWNLOADING", 970);
        tracker.observe(std::slice::from_ref(&t), at(0));
        assert_eq!(tracker.observe(std::slice::from_ref(&t), at(2)), 0);
        tracker.set_threshold(HOUR);
        assert_eq!(tracker.threshold(), HOUR);
        assert_eq!(tracker.observe(&[t], at(2)), 1);
    }

    #[test]
    fn a_stall_is_reported_once_until_it_clears() {
        let tracker = StallTracker::new(6 * HOUR);
        let stuck = || [transfer(1, "DOWNLOADING", 970)];
        tracker.observe(&stuck(), at(0));
        tracker.observe(&stuck(), at(7));
        assert!(tracker.first_report(1));
        tracker.observe(&stuck(), at(8));
        assert!(!tracker.first_report(1));
        // Progress ends the stall; the next one is reported again
        tracker.observe(&[transfer(1, "DOWNLOADING", 971)], at(9));
        tracker.observe(&[transfer(1, "DOWNLOADING", 971)], at(16));
        assert!(tracker.first_report(1));
        // Leaving the list forgets it too
        tracker.observe(&[], at(17));
        assert!(tracker.first_report(1));
    }

    #[test]
    fn progress_clears_a_stall_and_restarts_the_clock() {
        let tracker = StallTracker::new(6 * HOUR);
        tracker.observe(&[transfer(1, "DOWNLOADING", 970)], at(0));
        assert_eq!(
            tracker.observe(&[transfer(1, "DOWNLOADING", 970)], at(7)),
            1
        );
        assert_eq!(
            tracker.observe(&[transfer(1, "DOWNLOADING", 971)], at(8)),
            0
        );
        assert_eq!(tracker.get(1), None);
        assert_eq!(
            tracker.observe(&[transfer(1, "DOWNLOADING", 971)], at(13)),
            0
        );
        assert_eq!(
            tracker.observe(&[transfer(1, "DOWNLOADING", 971)], at(14)),
            1
        );
        assert_eq!(tracker.get(1).unwrap().since, at(8));
    }

    #[test]
    fn each_stall_sends_one_stuck_event() {
        // An id no other test uses, as the bus is shared
        const ID: i64 = 30_001;
        let mut rx = events::subscribe();
        let tracker = StallTracker::new(6 * HOUR);
        let mut t = transfer(ID, "DOWNLOADING", 970);
        t.size = Some(2000);
        t.percent_done = Some(48);
        for hour in [0, 6, 7, 8] {
            tracker.observe(std::slice::from_ref(&t), at(hour));
        }
        // Moves, then stalls again
        t.downloaded = Some(971);
        tracker.observe(std::slice::from_ref(&t), at(9));
        tracker.observe(std::slice::from_ref(&t), at(15));
        let mut stuck = Vec::new();
        while let Ok(event) = rx.try_recv() {
            if let Payload::TransferStuck(s) = &event.payload {
                if s.transfer_id == ID {
                    stuck.push(s.clone());
                }
            }
        }
        assert_eq!(stuck.len(), 2, "{stuck:?}");
        let first = &stuck[0];
        assert_eq!(first.name, format!("t{ID}"));
        assert_eq!(first.reason, "no progress");
        assert_eq!(
            first.stalled_since,
            chrono::DateTime::<chrono::Utc>::from(at(0))
        );
        assert_eq!((first.size_bytes, first.percent_done), (Some(2000), 48));
        assert_eq!(
            stuck[1].stalled_since,
            chrono::DateTime::<chrono::Utc>::from(at(9))
        );
    }

    /// Put.io restarting a transfer lowers its bytes; that is a change too
    #[test]
    fn fewer_bytes_count_as_a_change() {
        let tracker = StallTracker::new(6 * HOUR);
        tracker.observe(&[transfer(1, "DOWNLOADING", 970)], at(0));
        assert_eq!(tracker.observe(&[transfer(1, "DOWNLOADING", 10)], at(7)), 0);
    }

    #[test]
    fn only_downloading_transfers_can_stall() {
        let tracker = StallTracker::new(6 * HOUR);
        let others: Vec<Transfer> = [
            "IN_QUEUE",
            "WAITING",
            "PREPARING_DOWNLOAD",
            "COMPLETING",
            "SEEDING",
            "COMPLETED",
            "ERROR",
        ]
        .iter()
        .enumerate()
        .map(|(i, s)| transfer(i as i64 + 10, s, 500))
        .collect();
        tracker.observe(&others, at(0));
        assert_eq!(tracker.observe(&others, at(48)), 0);
        for t in &others {
            assert_eq!(tracker.get(t.id.clone()), None, "{}", t.status);
        }
    }

    #[test]
    fn leaving_downloading_or_the_list_forgets_the_transfer() {
        let tracker = StallTracker::new(6 * HOUR);
        tracker.observe(
            &[transfer(1, "DOWNLOADING", 5), transfer(2, "DOWNLOADING", 5)],
            at(0),
        );
        // 1 completes, 2 disappears
        tracker.observe(&[transfer(1, "COMPLETING", 5)], at(7));
        assert_eq!(tracker.stalled_count(), 0);
        // Both back and unchanged: their clocks start again
        let back = [transfer(1, "DOWNLOADING", 5), transfer(2, "DOWNLOADING", 5)];
        assert_eq!(tracker.observe(&back, at(8)), 0);
        assert_eq!(tracker.observe(&back, at(14)), 2);
    }

    #[test]
    fn reason_prefers_availability_then_peers() {
        let tracker = StallTracker::new(HOUR);
        let mut low = transfer(1, "DOWNLOADING", 5);
        low.availability = Some(92);
        low.peers_sending_to_us = Some(0);
        let mut lonely = transfer(2, "DOWNLOADING", 5);
        lonely.peers_sending_to_us = Some(0);
        let busy = transfer(3, "DOWNLOADING", 5);
        let all = [low, lonely, busy];
        tracker.observe(&all, at(0));
        assert_eq!(tracker.observe(&all, at(1)), 3);
        assert_eq!(
            tracker.get(1).unwrap().reason,
            StallReason::Availability(92)
        );
        assert_eq!(tracker.get(2).unwrap().reason, StallReason::NoPeers);
        assert_eq!(tracker.get(3).unwrap().reason, StallReason::NoProgress);
        assert_eq!(StallReason::Availability(92).label(), "availability 92%");
        assert_eq!(StallReason::NoPeers.label(), "no peers");
        assert_eq!(StallReason::NoProgress.label(), "no progress");
    }

    /// A clock that steps backwards never panics or stalls a transfer early
    #[test]
    fn clock_going_back_is_not_progress_or_stall() {
        let tracker = StallTracker::new(6 * HOUR);
        let t = transfer(1, "DOWNLOADING", 5);
        tracker.observe(std::slice::from_ref(&t), at(10));
        assert_eq!(tracker.observe(&[t], at(2)), 0);
    }

    fn upserts(changes: &[StallChange]) -> Vec<&StallRow> {
        changes
            .iter()
            .filter_map(|c| match c {
                StallChange::Upsert(row) => Some(row),
                StallChange::Delete(_) => None,
            })
            .collect()
    }

    fn secs(time: SystemTime) -> i64 {
        unix_secs(time)
    }

    fn stalled_row(id: i64, since: SystemTime) -> StallRow {
        StallRow {
            transfer_id: RemoteId::from(id),
            hash: None,
            downloaded: 970,
            changed_at: secs(since),
            stalled: true,
            reason: Some("availability:0".into()),
            readds: 1,
            keep_waiting: true,
            action: None,
            acted_at: None,
        }
    }

    #[test]
    fn reason_codes_round_trip() {
        for reason in [
            StallReason::Availability(0),
            StallReason::Availability(99),
            StallReason::NoPeers,
            StallReason::NoProgress,
        ] {
            assert_eq!(StallReason::from_code(&reason.code()), Some(reason));
        }
        assert_eq!(StallReason::from_code("availability:100"), None);
        assert_eq!(StallReason::from_code("something"), None);
    }

    #[test]
    fn a_restored_stall_keeps_its_start_and_is_not_announced_again() {
        let tracker = StallTracker::new(6 * HOUR);
        tracker.restore(vec![stalled_row(1, at(0))]);
        assert_eq!(tracker.get(1).unwrap().since, at(0));
        assert_eq!(tracker.stalled_count(), 1);
        // The first list after the restart: same bytes, still stalled since hour 0
        assert_eq!(
            tracker.observe(&[transfer(1, "DOWNLOADING", 970)], at(30)),
            1
        );
        let stall = tracker.get(1).unwrap();
        assert_eq!(stall.since, at(0));
        assert!(!tracker.first_report(1));
        // Nothing changed, so nothing to write
        assert!(tracker.drain_changes().is_empty());
    }

    #[test]
    fn a_restored_record_past_the_threshold_becomes_stalled_from_its_old_start() {
        let tracker = StallTracker::new(6 * HOUR);
        let mut row = stalled_row(1, at(0));
        row.stalled = false;
        row.reason = None;
        tracker.restore(vec![row]);
        tracker.observe(&[transfer(1, "DOWNLOADING", 970)], at(7));
        assert_eq!(tracker.get(1).unwrap().since, at(0));
        let changes = tracker.drain_changes();
        let rows = upserts(&changes);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].stalled);
        assert_eq!(rows[0].changed_at, secs(at(0)));
    }

    #[test]
    fn drain_reports_new_records_once() {
        let tracker = StallTracker::new(6 * HOUR);
        tracker.observe(&[transfer(1, "DOWNLOADING", 970)], at(0));
        let changes = tracker.drain_changes();
        assert_eq!(
            changes,
            vec![StallChange::Upsert(StallRow {
                transfer_id: RemoteId::from(1),
                hash: None,
                downloaded: 970,
                changed_at: secs(at(0)),
                stalled: false,
                reason: None,
                readds: 0,
                keep_waiting: false,
                action: None,
                acted_at: None,
            })]
        );
        tracker.observe(&[transfer(1, "DOWNLOADING", 970)], at(1));
        assert!(tracker.drain_changes().is_empty());
    }

    #[test]
    fn drain_reports_a_stall_starting() {
        let tracker = StallTracker::new(6 * HOUR);
        let t = || [transfer(1, "DOWNLOADING", 970)];
        tracker.observe(&t(), at(0));
        tracker.drain_changes();
        tracker.observe(&t(), at(6));
        let changes = tracker.drain_changes();
        let rows = upserts(&changes);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].stalled);
        assert_eq!(rows[0].reason.as_deref(), Some("no_progress"));
    }

    #[test]
    fn moving_bytes_reset_the_stall_but_keep_readds_and_keep_waiting() {
        let tracker = StallTracker::new(6 * HOUR);
        let mut row = stalled_row(1, at(0));
        row.action = Some("notified".into());
        row.acted_at = Some(secs(at(5)));
        row.hash = Some("0123456789abcdef0123456789abcdef01234567".into());
        tracker.restore(vec![row]);
        tracker.observe(&[transfer(1, "DOWNLOADING", 2_000)], at(10));
        let changes = tracker.drain_changes();
        let rows = upserts(&changes);
        assert_eq!(rows.len(), 1);
        let row = rows[0];
        assert_eq!(row.downloaded, 2_000);
        assert_eq!(row.changed_at, secs(at(10)));
        assert!(!row.stalled);
        assert_eq!(row.reason, None);
        assert_eq!(row.action, None);
        assert_eq!(row.acted_at, None);
        assert_eq!(row.readds, 1);
        assert!(row.keep_waiting);
        assert_eq!(
            row.hash.as_deref(),
            Some("0123456789abcdef0123456789abcdef01234567")
        );
        assert_eq!(tracker.get(1), None);
    }

    #[test]
    fn a_transfer_leaving_the_list_is_deleted() {
        let tracker = StallTracker::new(6 * HOUR);
        tracker.restore(vec![stalled_row(1, at(0))]);
        tracker.observe(&[transfer(2, "DOWNLOADING", 5)], at(1));
        let changes = tracker.drain_changes();
        assert!(changes.contains(&StallChange::Delete(RemoteId::from(1))));
        assert_eq!(upserts(&changes).len(), 1);
        // A finished one is dropped the same way
        tracker.observe(&[transfer(2, "COMPLETED", 5)], at(2));
        assert_eq!(
            tracker.drain_changes(),
            vec![StallChange::Delete(RemoteId::from(2))]
        );
    }

    #[test]
    fn the_hash_comes_from_the_magnet() {
        let tracker = StallTracker::new(6 * HOUR);
        let mut t = serde_json::to_value(transfer(1, "DOWNLOADING", 970)).unwrap();
        t["magneturi"] = "magnet:?xt=urn:btih:0123456789ABCDEF0123456789ABCDEF01234567&dn=x".into();
        let t: Transfer = serde_json::from_value(t).unwrap();
        tracker.observe(&[t], at(0));
        let changes = tracker.drain_changes();
        assert_eq!(
            upserts(&changes)[0].hash.as_deref(),
            Some("0123456789abcdef0123456789abcdef01234567")
        );
    }

    #[test]
    fn keep_waiting_and_actions_are_recorded_and_saved() {
        let tracker = StallTracker::new(6 * HOUR);
        tracker.observe(&[transfer(1, "DOWNLOADING", 5)], at(0));
        tracker.observe(&[transfer(1, "DOWNLOADING", 5)], at(7));
        tracker.drain_changes();
        assert!(!tracker.set_keep_waiting(&RemoteId::from(9), true));
        assert!(tracker.set_keep_waiting(&RemoteId::from(1), true));
        let changes = tracker.drain_changes();
        assert!(upserts(&changes)[0].keep_waiting);
        tracker.record_action(&RemoteId::from(1), "notified", at(8));
        let changes = tracker.drain_changes();
        let rows = upserts(&changes);
        assert_eq!(rows[0].action.as_deref(), Some("notified"));
        assert_eq!(rows[0].acted_at, Some(unix_secs(at(8))));
        assert_eq!(tracker.stalled_rows().len(), 1);
        // The same stall going on writes nothing more
        tracker.observe(&[transfer(1, "DOWNLOADING", 5)], at(9));
        assert!(tracker.drain_changes().is_empty());
    }

    #[test]
    fn a_readd_carries_the_count_to_the_new_id() {
        let tracker = StallTracker::new(6 * HOUR);
        tracker.observe(&[transfer(1, "DOWNLOADING", 5)], at(0));
        tracker.adopt_readd(&RemoteId::from(1), &transfer(2, "DOWNLOADING", 0), at(9));
        let row = tracker.row(&RemoteId::from(2)).unwrap();
        assert_eq!((row.readds, row.stalled), (1, false));
        assert_eq!(row.changed_at, unix_secs(at(9)));
        // The old id leaves the list, the new one keeps its count as bytes move
        tracker.observe(&[transfer(2, "DOWNLOADING", 50)], at(10));
        assert_eq!(tracker.row(&RemoteId::from(2)).unwrap().readds, 1);
        assert!(tracker.row(&RemoteId::from(1)).is_none());
    }
}
