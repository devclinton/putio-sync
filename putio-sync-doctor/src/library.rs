//! Library check (feature 063): compare what is on Put.io, what is on disk and what
//! Radarr/Sonarr still hold, and list what disagrees
//!
//! [`compare`] is pure: it takes one listing of the account and what the database holds,
//! and sorts every file into "in sync", "in progress", "left out on purpose" or a
//! [`Row`]. Reading it changes nothing. A row names at most one [`Fix`]; the API applies
//! it, after the user asks.

use crate::checks::Ctx;
use chrono::{DateTime, NaiveDateTime, Utc};
use putio_sync_client::RemoteId;
use putio_sync_client::{FileWalk, WalkedFile};
use putio_sync_core::config::{ArrKind, ArrServer};
use putio_sync_core::rules::{sanitize_name, Decision, Effective};
use putio_sync_db::arr::{ArrItem, ArrState};
use putio_sync_db::choices::Choice;
use putio_sync_db::models::{Download, HistoryAction, QueueItem};
use putio_sync_db::verify::VerifyProblem;
use putio_sync_download::choice::{Choices, Node, Nodes};
use putio_sync_download::DownloadConfig;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Rows kept per kind; the counts still cover everything
pub const MAX_ROWS_PER_KIND: usize = 500;
/// Items one fix request may name
pub const MAX_FIX_ITEMS: usize = 200;
/// A refresh asked for sooner than this after the last one returns the cached list
pub const MIN_REFRESH: Duration = Duration::from_secs(60);
/// A file newer than this is the next sync's to pick up, whatever the sync interval
const MIN_GRACE_SECS: i64 = 15 * 60;
/// An item Radarr/Sonarr have not taken this long after its files were on disk is listed
pub const ARR_WAIT_SECS: i64 = 24 * 3600;
/// Verify problems, rule decisions and free-up records read at most
const READ_LIMIT: i64 = 100_000;
/// Guards against a parent cycle in a malformed listing
const MAX_DEPTH: usize = 64;

/// What disagrees
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// On Put.io, wanted by the rules, never downloaded
    NotDownloaded,
    /// Downloaded; the Put.io copy is gone (delete after download is off)
    GoneFromPutio,
    /// Downloaded and still on Put.io although delete after download is on
    LeftOnPutio,
    /// The download failed or stopped part way, or the file on disk is the wrong size
    Incomplete,
    /// The file on disk failed its check against Put.io (feature 034)
    FailedCheck,
    /// On disk for Radarr/Sonarr, which have not imported it
    ArrWaiting,
}

impl Kind {
    pub const ALL: [Kind; 6] = [
        Kind::NotDownloaded,
        Kind::Incomplete,
        Kind::FailedCheck,
        Kind::LeftOnPutio,
        Kind::GoneFromPutio,
        Kind::ArrWaiting,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::NotDownloaded => "not_downloaded",
            Kind::GoneFromPutio => "gone_from_putio",
            Kind::LeftOnPutio => "left_on_putio",
            Kind::Incomplete => "incomplete",
            Kind::FailedCheck => "failed_check",
            Kind::ArrWaiting => "arr_waiting",
        }
    }

    /// Whether rows of this kind make the doctor check a warning. A missing Put.io copy
    /// and an item an *arr has not removed both have ordinary causes, so they are notes.
    pub fn warns(self) -> bool {
        !matches!(self, Kind::GoneFromPutio | Kind::ArrWaiting)
    }
}

/// The one fix a row offers
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fix {
    /// Queue the file, with the filters a sync applies
    Download,
    /// Queue the file again, over what is on disk
    Requeue,
    /// Delete the Put.io copy. Asks first.
    DeletePutio,
    /// A link to the *arr app's queue; putio-sync changes nothing
    OpenArr,
}

impl Fix {
    pub fn as_str(self) -> &'static str {
        match self {
            Fix::Download => "download",
            Fix::Requeue => "requeue",
            Fix::DeletePutio => "delete_putio",
            Fix::OpenArr => "open_arr",
        }
    }

    /// Deletes something, so the request must carry `"confirm": true`
    pub fn destructive(self) -> bool {
        self == Fix::DeletePutio
    }

    /// Applied by the server; `open_arr` is a link
    pub fn applies(self) -> bool {
        self != Fix::OpenArr
    }
}

impl std::str::FromStr for Fix {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, ()> {
        [Fix::Download, Fix::Requeue, Fix::DeletePutio, Fix::OpenArr]
            .into_iter()
            .find(|fix| fix.as_str() == s)
            .ok_or(())
    }
}

/// One disagreement
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    /// `<kind>:<file id>`, or `arr_waiting:<hash>`
    pub key: String,
    pub kind: Kind,
    pub name: String,
    /// Where it is: the Put.io path, or the local path when Put.io has no copy
    pub path: String,
    /// Bytes
    pub size: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_id: Option<RemoteId>,
    /// Why, as a stable code the UI turns into words: `queue_failed`, `stopped`,
    /// `wrong_size`, `mismatch`, `missing`, `unreadable`, `gave_up`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<Fix>,
    /// `open_arr`: the app's queue page
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// `open_arr`: the app's name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    /// Unix seconds since when (`arr_waiting`: when its files were on disk)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// The local file the fix acts on or checks first
    #[serde(skip)]
    pub local_path: Option<PathBuf>,
}

/// How many of each kind, before the row cap
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct KindCounts {
    pub not_downloaded: u64,
    pub incomplete: u64,
    pub failed_check: u64,
    pub left_on_putio: u64,
    pub gone_from_putio: u64,
    pub arr_waiting: u64,
}

impl KindCounts {
    pub fn get(&self, kind: Kind) -> u64 {
        match kind {
            Kind::NotDownloaded => self.not_downloaded,
            Kind::Incomplete => self.incomplete,
            Kind::FailedCheck => self.failed_check,
            Kind::LeftOnPutio => self.left_on_putio,
            Kind::GoneFromPutio => self.gone_from_putio,
            Kind::ArrWaiting => self.arr_waiting,
        }
    }

    fn slot(&mut self, kind: Kind) -> &mut u64 {
        match kind {
            Kind::NotDownloaded => &mut self.not_downloaded,
            Kind::Incomplete => &mut self.incomplete,
            Kind::FailedCheck => &mut self.failed_check,
            Kind::LeftOnPutio => &mut self.left_on_putio,
            Kind::GoneFromPutio => &mut self.gone_from_putio,
            Kind::ArrWaiting => &mut self.arr_waiting,
        }
    }

    pub fn total(&self) -> u64 {
        Kind::ALL.iter().map(|k| self.get(*k)).sum()
    }

    /// Rows that make the doctor check a warning
    pub fn warnings(&self) -> u64 {
        Kind::ALL
            .iter()
            .filter(|k| k.warns())
            .map(|k| self.get(*k))
            .sum()
    }
}

/// One comparison: a snapshot, kept until the next one
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Library {
    /// When Put.io was listed
    pub taken_at: DateTime<Utc>,
    /// False when the listing was cut short or a folder failed to list. Then nothing is
    /// reported as gone from Put.io.
    pub complete: bool,
    pub folders_listed: u64,
    pub listing_errors: u64,
    /// Put.io calls this snapshot made
    pub putio_calls: u64,
    /// Files on Put.io
    pub files: u64,
    /// Downloaded, or already in the download folder
    pub in_sync: u64,
    /// Queued, downloading, paused, held, new since the last sync, or with Radarr/Sonarr
    pub in_progress: u64,
    /// Left out by a folder rule, a filter, stream mode or a file choice
    pub excluded: u64,
    pub counts: KindCounts,
    /// At most [`MAX_ROWS_PER_KIND`] of each kind
    pub rows: Vec<Row>,
    /// Some rows were left out of `rows`
    pub truncated: bool,
    /// The global `download.delete_after_download`
    pub delete_after_download: bool,
    pub duration_ms: u64,
}

impl Library {
    /// The row with `key`, if it is still listed
    pub fn row(&self, key: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.key == key)
    }

    /// Drop the rows a fix dealt with
    pub fn without(&self, keys: &HashSet<String>) -> Library {
        let mut next = self.clone();
        next.rows.retain(|row| {
            let gone = keys.contains(&row.key);
            if gone {
                let slot = next.counts.slot(row.kind);
                *slot = slot.saturating_sub(1);
            }
            !gone
        });
        next
    }
}

/// What a local path holds
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Local {
    /// A file of this many bytes
    File(u64),
    Missing,
    /// It could not be read (an unmounted share, a permission); nothing is concluded
    Unknown,
}

/// What the disk holds at `path`
pub fn stat(path: &Path) -> Local {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => Local::File(meta.len()),
        Ok(_) => Local::Unknown,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Local::Missing,
        Err(_) => Local::Unknown,
    }
}

/// An *arr item and when it last changed (Unix seconds)
#[derive(Debug, Clone)]
pub struct ArrEntry {
    pub item: ArrItem,
    pub updated: i64,
    /// Put.io ids of the files it tracks
    pub files: Vec<RemoteId>,
}

/// Everything [`compare`] reads
pub struct Inputs<'a> {
    /// Unix seconds
    pub now: i64,
    pub walk: &'a FileWalk,
    pub config: DownloadConfig,
    /// A Put.io file younger than this is the next sync's
    pub grace_secs: i64,
    /// `downloads` rows that completed
    pub completed: Vec<Download>,
    /// `downloads` rows that did not
    pub unfinished: Vec<Download>,
    pub queue: Vec<QueueItem>,
    pub choices: Vec<Choice>,
    /// Files a rule, a filter or a filter plugin already refused
    pub decided: HashSet<RemoteId>,
    /// Files stream mode keeps on Put.io
    pub streamed: HashSet<RemoteId>,
    /// Root items of transfers whose release check has not finished (feature 042)
    pub gated: HashSet<RemoteId>,
    /// Files whose Put.io delete waits for the pipeline (feature 025)
    pub deferred: HashSet<RemoteId>,
    /// Files the storage free-up deleted from Put.io (feature 033)
    pub freed: HashSet<RemoteId>,
    pub problems: Vec<VerifyProblem>,
    pub arr: Vec<ArrEntry>,
    pub arr_servers: Vec<ArrServer>,
}

/// Collects rows under the cap
#[derive(Default)]
struct Rows {
    rows: Vec<Row>,
    counts: KindCounts,
    kept: HashMap<Kind, usize>,
    truncated: bool,
}

impl Rows {
    fn push(&mut self, row: Row) {
        *self.counts.slot(row.kind) += 1;
        let kept = self.kept.entry(row.kind).or_default();
        if *kept >= MAX_ROWS_PER_KIND {
            self.truncated = true;
            return;
        }
        *kept += 1;
        self.rows.push(row);
    }
}

fn row(kind: Kind, file_id: impl Into<RemoteId>, name: &str, path: String, size: i64) -> Row {
    let file_id: RemoteId = file_id.into();
    Row {
        key: format!("{}:{}", kind.as_str(), file_id),
        kind,
        name: name.to_string(),
        path,
        size,
        file_id: Some(file_id),
        reason: None,
        fix: None,
        url: None,
        app: None,
        since: None,
        local_path: None,
    }
}

/// The nearest ancestor of `id` (or `id`) for which `hit` answers
fn ancestor<T>(
    id: &RemoteId,
    parents: &HashMap<RemoteId, RemoteId>,
    hit: impl Fn(&RemoteId) -> Option<T>,
) -> Option<T> {
    let mut current = id;
    for _ in 0..MAX_DEPTH {
        if let Some(found) = hit(current) {
            return Some(found);
        }
        current = parents.get(current)?;
    }
    None
}

/// The folder of a Put.io path (`/A/B/f.mkv`) as the sync names it on disk: `A/B`
pub fn folder_of(path: &str) -> String {
    let mut parts: Vec<String> = path
        .split('/')
        .filter(|p| !p.is_empty())
        .map(sanitize_name)
        .collect();
    parts.pop();
    parts.join("/")
}

/// The folder of a local path relative to the download folder; empty outside it
pub fn local_folder(local: &Path, target: &Path) -> String {
    local
        .parent()
        .and_then(|p| p.strip_prefix(target).ok())
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}

/// Put.io's `created_at` as Unix seconds
fn created(file: &WalkedFile) -> Option<i64> {
    let text = file.created_at.as_deref()?;
    NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S")
        .ok()
        .map(|t| t.and_utc().timestamp())
}

/// The *arr app an item belongs to: the one whose legacy category matches, the only one
/// configured, or the one whose kind the category names
fn arr_server<'a>(category: &str, servers: &'a [ArrServer]) -> Option<&'a ArrServer> {
    let category = category.to_ascii_lowercase();
    if let Some(server) = servers.iter().find(|s| {
        s.category
            .as_deref()
            .is_some_and(|c| !c.is_empty() && c.eq_ignore_ascii_case(&category))
    }) {
        return Some(server);
    }
    if let [only] = servers {
        return Some(only);
    }
    let kind = if category.contains("radarr") || category.contains("movie") {
        ArrKind::Radarr
    } else if category.contains("sonarr") || category.contains("tv") || category.contains("serie") {
        ArrKind::Sonarr
    } else {
        return None;
    };
    let mut of_kind = servers.iter().filter(|s| s.kind == kind);
    match (of_kind.next(), of_kind.next()) {
        (Some(server), None) => Some(server),
        _ => None,
    }
}

fn arr_name(server: &ArrServer) -> String {
    server.name.clone().unwrap_or_else(|| {
        match server.kind {
            ArrKind::Radarr => "Radarr",
            ArrKind::Sonarr => "Sonarr",
        }
        .to_string()
    })
}

/// Sort every file into in sync, in progress, left out or a row. `local` says what the
/// disk holds at a path. Nothing is changed.
pub fn compare(input: Inputs<'_>, local: impl Fn(&Path) -> Local) -> Library {
    let walk = input.walk;
    let target = input.config.target_directory.clone();
    let complete = walk.complete && walk.errors.is_empty();
    let mut out = Rows::default();
    let (mut files, mut in_sync, mut in_progress, mut excluded) = (0_u64, 0_u64, 0_u64, 0_u64);

    let parents: HashMap<RemoteId, RemoteId> = walk
        .files
        .iter()
        .map(|f| (f.id.clone(), f.parent_id.clone()))
        .collect();
    let on_putio: HashSet<RemoteId> = walk
        .files
        .iter()
        .filter(|f| !f.is_folder)
        .map(|f| f.id.clone())
        .collect();
    let completed: HashMap<RemoteId, &Download> = input
        .completed
        .iter()
        .map(|d| (d.file_id.clone(), d))
        .collect();
    let unfinished: HashMap<RemoteId, &Download> = input
        .unfinished
        .iter()
        .map(|d| (d.file_id.clone(), d))
        .collect();
    let queue: HashMap<RemoteId, &QueueItem> =
        input.queue.iter().map(|q| (q.file_id.clone(), q)).collect();
    let choices = Choices::new(input.choices);
    let nodes: Nodes = if choices.is_empty() {
        Nodes::new()
    } else {
        walk.files
            .iter()
            .map(|f| {
                let node = Node {
                    parent: Some(f.parent_id.clone()),
                    name: sanitize_name(&f.name),
                };
                (f.id.clone(), node)
            })
            .collect()
    };
    // Shared folders and what is under them are never offered for deletion
    let shared: HashSet<RemoteId> = walk
        .files
        .iter()
        .filter(|f| f.is_shared)
        .map(|f| f.id.clone())
        .collect();
    // Files an *arr item tracks, by root item and by file
    let mut arr_roots: HashMap<RemoteId, ArrState> = HashMap::new();
    let mut arr_files: HashMap<RemoteId, ArrState> = HashMap::new();
    for entry in &input.arr {
        if let Some(root) = entry.item.file_id.clone() {
            arr_roots.insert(root, entry.item.state);
        }
        for id in &entry.files {
            arr_files.insert((*id).clone(), entry.item.state);
        }
    }
    // A problem a newer check or a queued re-download has not dealt with, newest first
    let mut problems: HashMap<RemoteId, &VerifyProblem> = HashMap::new();
    for problem in &input.problems {
        problems.entry(problem.file_id.clone()).or_insert(problem);
    }
    let mut folders: HashMap<String, Effective> = HashMap::new();

    for file in walk.files.iter().filter(|f| !f.is_folder) {
        files += 1;
        let putio_path = file.path.clone();
        let folder = folder_of(&file.path);
        let queued = queue.get(&file.id).map(|q| q.status.as_str());
        // A queue row decides first: the file is on its way, waiting, or it failed
        match queued {
            Some("pending" | "downloading" | "paused") => {
                in_progress += 1;
                continue;
            }
            Some("failed") => {
                let mut r = row(
                    Kind::Incomplete,
                    file.id.clone(),
                    &file.name,
                    putio_path,
                    file.size,
                );
                r.reason = Some("queue_failed");
                r.fix = Some(Fix::Requeue);
                out.push(r);
                continue;
            }
            _ => {}
        }
        let arr = arr_files
            .get(&file.id)
            .copied()
            .or_else(|| ancestor(&file.id, &parents, |id| arr_roots.get(id).copied()));

        if let Some(done) = completed.get(&file.id) {
            let path = PathBuf::from(&done.local_path);
            let on_disk = local(&path);
            // A check that failed and was not queued again
            if let Some(problem) = problems.get(&file.id).filter(|p| !p.queued) {
                let reason = match problem.result.as_str() {
                    "mismatch" => Some("mismatch"),
                    "unreadable" => Some("unreadable"),
                    "failed" => Some("gave_up"),
                    // Moved or renamed since (an *arr import, a tidy-up): not a fault
                    _ => None,
                };
                if let Some(reason) = reason {
                    let mut r = row(
                        Kind::FailedCheck,
                        file.id.clone(),
                        &file.name,
                        putio_path,
                        file.size,
                    );
                    r.reason = Some(reason);
                    r.fix = Some(Fix::Requeue);
                    r.local_path = Some(path);
                    out.push(r);
                    continue;
                }
            }
            if let Local::File(len) = on_disk {
                if done.file_size >= 0 && len != done.file_size as u64 {
                    let mut r = row(
                        Kind::Incomplete,
                        file.id.clone(),
                        &file.name,
                        putio_path,
                        file.size,
                    );
                    r.reason = Some("wrong_size");
                    r.fix = Some(Fix::Requeue);
                    r.local_path = Some(path);
                    out.push(r);
                    continue;
                }
            }
            let rules = folders
                .entry(folder.clone())
                .or_insert_with(|| input.config.effective(&folder));
            let old_enough = created(file).is_none_or(|at| input.now - at >= input.grace_secs);
            let leftover = rules.delete_after_download.value
                && arr.is_none()
                && !file.is_shared
                && ancestor(&file.id, &parents, |id| shared.contains(id).then_some(())).is_none()
                && !input.streamed.contains(&file.id)
                && !input.deferred.contains(&file.id)
                && old_enough
                && done.file_size == file.size
                && on_disk == Local::File(file.size.max(0) as u64);
            if leftover {
                let mut r = row(
                    Kind::LeftOnPutio,
                    file.id.clone(),
                    &file.name,
                    putio_path,
                    file.size,
                );
                r.fix = Some(Fix::DeletePutio);
                r.local_path = Some(path);
                out.push(r);
            } else {
                in_sync += 1;
            }
            continue;
        }
        if queued == Some("completed") {
            in_sync += 1;
            continue;
        }
        if ancestor(&file.id, &parents, |id| {
            input.gated.contains(id).then_some(())
        })
        .is_some()
        {
            in_progress += 1;
            continue;
        }
        // Radarr/Sonarr's files follow their item, not the sync
        match arr {
            Some(ArrState::Putio | ArrState::Local) => {
                in_progress += 1;
                continue;
            }
            Some(_) => {
                excluded += 1;
                continue;
            }
            None => {}
        }
        let chosen = choices.wanted(file.id.clone(), &nodes);
        if chosen == Some(false)
            || input.decided.contains(&file.id)
            || input.streamed.contains(&file.id)
        {
            excluded += 1;
            continue;
        }
        let rules = folders
            .entry(folder.clone())
            .or_insert_with(|| input.config.effective(&folder));
        if chosen != Some(true) && rules.decide(&file.name) != Decision::Download {
            excluded += 1;
            continue;
        }
        // Newer than the last sync could have seen
        if created(file).is_some_and(|at| input.now - at < input.grace_secs) {
            in_progress += 1;
            continue;
        }
        let expected = target.join(&folder).join(sanitize_name(&file.name));
        match local(&expected) {
            Local::File(len) if len == file.size.max(0) as u64 => {
                in_sync += 1;
                continue;
            }
            // Unreadable disk: say nothing rather than guess
            Local::Unknown => {
                in_progress += 1;
                continue;
            }
            _ => {}
        }
        if unfinished.contains_key(&file.id) {
            let mut r = row(
                Kind::Incomplete,
                file.id.clone(),
                &file.name,
                putio_path,
                file.size,
            );
            r.reason = Some("stopped");
            r.fix = Some(Fix::Download);
            out.push(r);
            continue;
        }
        let mut r = row(
            Kind::NotDownloaded,
            file.id.clone(),
            &file.name,
            putio_path,
            file.size,
        );
        r.fix = Some(Fix::Download);
        out.push(r);
    }

    // Downloaded, and Put.io has no copy. Only a whole listing can say that.
    if complete {
        for done in &input.completed {
            if on_putio.contains(&done.file_id)
                || parents.contains_key(&done.file_id)
                || input.freed.contains(&done.file_id)
                || arr_files.contains_key(&done.file_id)
                || queue.contains_key(&done.file_id)
            {
                continue;
            }
            let path = PathBuf::from(&done.local_path);
            let folder = local_folder(&path, &target);
            let rules = folders
                .entry(folder.clone())
                .or_insert_with(|| input.config.effective(&folder));
            // Expected with delete after download; and only worth a line while the
            // local copy is there
            if rules.delete_after_download.value || !matches!(local(&path), Local::File(_)) {
                continue;
            }
            let mut r = row(
                Kind::GoneFromPutio,
                done.file_id.clone(),
                &done.filename,
                done.local_path.clone(),
                done.file_size,
            );
            r.local_path = Some(path);
            out.push(r);
        }
    }

    // Finished for Radarr/Sonarr long ago, and the files are still where they were put
    for entry in &input.arr {
        let item = &entry.item;
        if item.state != ArrState::Done || input.now - entry.updated < ARR_WAIT_SECS {
            continue;
        }
        let Some(output) = item.output_name.as_deref().filter(|n| !n.is_empty()) else {
            continue;
        };
        let path = target.join(&item.category).join(output);
        if !path.exists() {
            continue;
        }
        let server = arr_server(&item.category, &input.arr_servers);
        out.push(Row {
            key: format!("{}:{}", Kind::ArrWaiting.as_str(), item.hash),
            kind: Kind::ArrWaiting,
            name: item.name.clone(),
            path: path.to_string_lossy().into_owned(),
            size: item.total_size,
            file_id: item.file_id.clone(),
            reason: None,
            fix: server.map(|_| Fix::OpenArr),
            url: server.map(|s| format!("{}/activity/queue", s.url.trim_end_matches('/'))),
            app: server.map(arr_name),
            since: Some(entry.updated),
            local_path: Some(path),
        });
    }

    Library {
        taken_at: DateTime::from_timestamp(input.now, 0).unwrap_or_else(Utc::now),
        complete,
        folders_listed: walk.folders_listed as u64,
        listing_errors: walk.errors.len() as u64,
        putio_calls: 0,
        files,
        in_sync,
        in_progress,
        excluded,
        counts: out.counts,
        rows: out.rows,
        truncated: out.truncated,
        delete_after_download: input.config.delete_after_download,
        duration_ms: 0,
    }
}

/// Read what [`compare`] needs and run it over `walk`
pub(crate) async fn build(ctx: &Ctx, walk: &FileWalk) -> Result<Library, String> {
    let started = std::time::Instant::now();
    let db = ctx.db.as_ref().ok_or("Needs the database.")?;
    let fail = |what: &str, e: &dyn std::fmt::Display| format!("Could not read {what}: {e}");
    let completed = db
        .downloads()
        .completed_rows()
        .await
        .map_err(|e| fail("the downloads", &e))?;
    let unfinished = db
        .downloads()
        .list_incomplete()
        .await
        .map_err(|e| fail("the downloads", &e))?;
    let queue = db
        .queue()
        .get_all()
        .await
        .map_err(|e| fail("the queue", &e))?;
    let mut choices = db
        .choices()
        .all()
        .await
        .map_err(|e| fail("the file choices", &e))?;
    let decided = db
        .rule_decisions()
        .recent(READ_LIMIT)
        .await
        .map_err(|e| fail("the rule decisions", &e))?
        .into_iter()
        .map(|d| d.file_id)
        .collect();
    let streamed = db
        .stream_files()
        .ids()
        .await
        .map_err(|e| fail("the streamed files", &e))?;
    let deferred = db
        .deferred_deletes()
        .list()
        .await
        .map_err(|e| fail("the pipeline", &e))?
        .into_iter()
        .map(|d| d.file_id)
        .collect();
    let freed = db
        .history()
        .query(Some(HistoryAction::Deleted), READ_LIMIT, 0, None)
        .await
        .map_err(|e| fail("the history", &e))?
        .into_iter()
        .map(|h| h.file_id)
        .collect();
    let problems = db
        .verify()
        .open_problems(READ_LIMIT)
        .await
        .map_err(|e| fail("the verify problems", &e))?;
    let pending_checks: HashSet<RemoteId> = match db.releases().has_pending().await {
        Ok(true) => db
            .releases()
            .pending_transfer_ids()
            .await
            .map_err(|e| fail("the release checks", &e))?
            .into_iter()
            .collect(),
        Ok(false) => HashSet::new(),
        Err(e) => return Err(fail("the release checks", &e)),
    };
    // The transfer list is only asked for when something needs a transfer's root item
    let mut calls = walk.folders_listed as u64 + walk.errors.len() as u64;
    let mut gated = HashSet::new();
    if !pending_checks.is_empty() || choices.iter().any(|c| c.root_file_id.is_none()) {
        calls += 1;
        let transfers = ctx
            .transfers()
            .await
            .map_err(|e| format!("Could not list the transfers: {e}"))?;
        for transfer in transfers {
            let Some(root) = transfer.file_id.clone() else {
                continue;
            };
            if pending_checks.contains(&transfer.id) {
                gated.insert(root.clone());
            }
            for choice in choices
                .iter_mut()
                .filter(|c| c.transfer_id == transfer.id && c.root_file_id.is_none())
            {
                choice.root_file_id = Some(root.clone());
            }
        }
    }
    let times = db
        .arr()
        .times()
        .await
        .map_err(|e| fail("the Radarr/Sonarr items", &e))?;
    let mut arr = Vec::new();
    for item in db
        .arr()
        .list()
        .await
        .map_err(|e| fail("the Radarr/Sonarr items", &e))?
    {
        let files = db
            .arr()
            .files(&item.hash)
            .await
            .map_err(|e| fail("the Radarr/Sonarr items", &e))?
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let updated = times.get(&item.hash).map_or(0, |(_, updated)| *updated);
        arr.push(ArrEntry {
            item,
            updated,
            files,
        });
    }
    let now = Utc::now().timestamp();
    let input = Inputs {
        now,
        walk,
        config: DownloadConfig::from(&ctx.config.download),
        grace_secs: grace_secs(ctx.config.sync.interval_secs),
        completed,
        unfinished,
        queue,
        choices,
        decided,
        streamed,
        gated,
        deferred,
        freed,
        problems,
        arr,
        arr_servers: ctx.config.arr.servers.clone(),
    };
    let mut library = compare(input, stat);
    library.putio_calls = calls;
    library.duration_ms = started.elapsed().as_millis() as u64;
    Ok(library)
}

/// Two sync intervals, and at least [`MIN_GRACE_SECS`]
pub fn grace_secs(sync_interval_secs: u64) -> i64 {
    (sync_interval_secs.saturating_mul(2) as i64).max(MIN_GRACE_SECS)
}

#[cfg(test)]
mod tests;
