//! `compare` over made-up listings: every kind, and every way a file must not be reported

use super::*;
use putio_sync_core::config::DownloadConfig as CoreDownload;
use putio_sync_core::rules::FolderRule;
use putio_sync_db::arr::BlocklistState;

const NOW: i64 = 1_800_000_000;
const TARGET: &str = "/dl";

fn file(id: i64, parent: i64, path: &str, size: i64) -> WalkedFile {
    WalkedFile {
        id: id.into(),
        name: path.rsplit('/').next().unwrap().to_string(),
        size,
        parent_id: parent.into(),
        path: path.to_string(),
        is_folder: false,
        extension: None,
        created_at: Some("2020-01-01T00:00:00".to_string()),
        is_shared: false,
        crc32: None,
    }
}

fn folder(id: i64, parent: i64, path: &str) -> WalkedFile {
    WalkedFile {
        is_folder: true,
        ..file(id, parent, path, 0)
    }
}

fn walk(files: Vec<WalkedFile>) -> FileWalk {
    FileWalk {
        files,
        complete: true,
        folders_listed: 1,
        errors: Vec::new(),
    }
}

fn done(file_id: i64, name: &str, size: i64) -> Download {
    Download {
        id: file_id,
        file_id: file_id.into(),
        filename: name.to_string(),
        file_size: size,
        local_path: format!("{TARGET}/{name}"),
        downloaded_at: "2026-01-01 00:00:00".to_string(),
        status: "completed".to_string(),
        retry_count: 0,
        crc32: None,
        verify: None,
        verified_at: None,
    }
}

fn queued(file_id: i64, status: &str) -> QueueItem {
    QueueItem {
        id: file_id,
        file_id: file_id.into(),
        filename: "q".to_string(),
        file_size: 1,
        download_url: String::new(),
        relative_path: String::new(),
        priority: 0,
        status: status.to_string(),
        created_at: String::new(),
        updated_at: String::new(),
        save_as: None,
        fixed_path: false,
        redownload: false,
        claim: 0,
    }
}

fn problem(file_id: i64, result: &str, queued: bool) -> VerifyProblem {
    VerifyProblem {
        id: file_id,
        run_id: None,
        source: "run".to_string(),
        file_id: file_id.into(),
        name: "p".to_string(),
        local_path: None,
        result: result.to_string(),
        detail: None,
        queued,
        at: String::new(),
        fixed_at: None,
    }
}

fn arr(hash: &str, state: ArrState, root: Option<i64>, age: i64) -> ArrEntry {
    ArrEntry {
        item: ArrItem {
            id: 1,
            hash: hash.to_string(),
            name: format!("Item {hash}"),
            category: "radarr".to_string(),
            transfer_id: Some(1.into()),
            file_id: root.map(Into::into),
            output_name: Some(format!("out-{hash}")),
            total_size: 10,
            putio_status: None,
            putio_percent: 100,
            putio_eta: None,
            state,
            error: None,
            blocklist: BlocklistState::None,
            blocklist_attempts: 0,
        },
        updated: NOW - age,
        files: Vec::new(),
    }
}

fn inputs(walk: &FileWalk, change: impl FnOnce(&mut CoreDownload)) -> Inputs<'_> {
    let mut download = CoreDownload {
        target_directory: PathBuf::from(TARGET),
        ..CoreDownload::default()
    };
    change(&mut download);
    Inputs {
        now: NOW,
        walk,
        config: DownloadConfig::from(&download),
        grace_secs: 900,
        completed: Vec::new(),
        unfinished: Vec::new(),
        queue: Vec::new(),
        choices: Vec::new(),
        decided: HashSet::new(),
        streamed: HashSet::new(),
        gated: HashSet::new(),
        deferred: HashSet::new(),
        freed: HashSet::new(),
        problems: Vec::new(),
        arr: Vec::new(),
        arr_servers: Vec::new(),
    }
}

/// A disk that holds exactly `files`
fn disk(files: &[(&str, u64)]) -> impl Fn(&Path) -> Local {
    let files: HashMap<PathBuf, u64> = files
        .iter()
        .map(|(path, size)| (PathBuf::from(path), *size))
        .collect();
    move |path| files.get(path).map_or(Local::Missing, |s| Local::File(*s))
}

fn kinds(library: &Library) -> Vec<(Kind, Option<i64>)> {
    library
        .rows
        .iter()
        .map(|r| (r.kind, r.file_id.as_ref().and_then(|id| id.number())))
        .collect()
}

#[test]
fn a_wanted_file_never_downloaded_is_listed_with_download() {
    let walk = walk(vec![file(1, 0, "/a.mkv", 10)]);
    let library = compare(inputs(&walk, |_| {}), disk(&[]));
    assert_eq!(kinds(&library), vec![(Kind::NotDownloaded, Some(1))]);
    let row = &library.rows[0];
    assert_eq!(row.key, "not_downloaded:1");
    assert_eq!(row.fix, Some(Fix::Download));
    assert_eq!(row.path, "/a.mkv");
    assert_eq!(library.counts.not_downloaded, 1);
    assert_eq!((library.files, library.in_sync), (1, 0));
}

#[test]
fn files_left_out_on_purpose_are_not_reported() {
    let walk = walk(vec![
        folder(10, 0, "/Skip"),
        file(1, 10, "/Skip/a.mkv", 10),
        // Blocked by the default extension list
        file(2, 0, "/setup.exe", 10),
        // Kept out by the glob blacklist
        file(3, 0, "/sample-a.mkv", 10),
        // Refused before (a rule since changed, or a filter plugin)
        file(4, 0, "/b.mkv", 10),
        // Stream mode keeps it on Put.io
        file(5, 0, "/c.mkv", 10),
        // A file choice left it out
        folder(20, 0, "/Pack"),
        file(6, 20, "/Pack/extra.mkv", 10),
    ]);
    let mut input = inputs(&walk, |d| {
        d.blacklist_patterns = Some("sample-*".to_string());
        d.rules.push(FolderRule {
            path: "Skip".to_string(),
            skip: Some(true),
            ..FolderRule::default()
        });
    });
    input.decided.insert(4.into());
    input.streamed.insert(5.into());
    input.choices.push(Choice {
        transfer_id: 7.into(),
        root_file_id: Some(20.into()),
        others_wanted: false,
        pending: false,
        files: HashMap::new(),
    });
    let library = compare(input, disk(&[]));
    assert_eq!(kinds(&library), vec![]);
    assert_eq!(library.excluded, 6);
}

#[test]
fn a_file_a_choice_wants_is_listed_even_where_a_rule_skips_the_folder() {
    let walk = walk(vec![
        folder(20, 0, "/Skip"),
        file(6, 20, "/Skip/e01.mkv", 10),
    ]);
    let mut input = inputs(&walk, |d| {
        d.rules.push(FolderRule {
            path: "Skip".to_string(),
            skip: Some(true),
            ..FolderRule::default()
        });
    });
    input.choices.push(Choice {
        transfer_id: 7.into(),
        root_file_id: Some(20.into()),
        others_wanted: true,
        pending: false,
        files: HashMap::new(),
    });
    let library = compare(input, disk(&[]));
    assert_eq!(kinds(&library), vec![(Kind::NotDownloaded, Some(6))]);
}

#[test]
fn files_on_their_way_are_in_progress() {
    let mut new = file(4, 0, "/new.mkv", 10);
    new.created_at = Some(
        DateTime::from_timestamp(NOW - 60, 0)
            .unwrap()
            .format("%Y-%m-%dT%H:%M:%S")
            .to_string(),
    );
    let walk = walk(vec![
        file(1, 0, "/pending.mkv", 10),
        file(2, 0, "/downloading.mkv", 10),
        // Paused by hand, or held with its transfer
        file(3, 0, "/paused.mkv", 10),
        new,
        // Under a transfer whose release check has not finished
        folder(30, 0, "/Gated"),
        file(5, 30, "/Gated/a.mkv", 10),
        // Radarr/Sonarr's, still downloading
        folder(40, 0, "/Arr"),
        file(6, 40, "/Arr/movie.mkv", 10),
    ]);
    let mut input = inputs(&walk, |_| {});
    input.queue = vec![
        queued(1, "pending"),
        queued(2, "downloading"),
        queued(3, "paused"),
    ];
    input.gated.insert(30.into());
    input.arr.push(arr("aa", ArrState::Local, Some(40), 60));
    let library = compare(input, disk(&[]));
    assert_eq!(kinds(&library), vec![]);
    assert_eq!(library.in_progress, 6);
}

#[test]
fn a_file_already_in_the_download_folder_is_in_sync() {
    // Put there by something else (a first sync over an existing folder)
    let walk = walk(vec![
        folder(10, 0, "/Shows"),
        file(1, 10, "/Shows/e01.mkv", 10),
    ]);
    let library = compare(inputs(&walk, |_| {}), disk(&[("/dl/Shows/e01.mkv", 10)]));
    assert_eq!(kinds(&library), vec![]);
    assert_eq!(library.in_sync, 1);
}

#[test]
fn an_unreadable_disk_reports_nothing() {
    let walk = walk(vec![file(1, 0, "/a.mkv", 10)]);
    let library = compare(inputs(&walk, |_| {}), |_: &Path| Local::Unknown);
    assert_eq!(kinds(&library), vec![]);
}

#[test]
fn a_downloaded_file_is_in_sync_wherever_it_went() {
    // Moved by an *arr import or the pipeline: the local file is not where it was saved
    let walk = walk(vec![file(1, 0, "/a.mkv", 10)]);
    let mut input = inputs(&walk, |_| {});
    input.completed.push(done(1, "a.mkv", 10));
    input.problems.push(problem(1, "missing", false));
    let library = compare(input, disk(&[]));
    assert_eq!(kinds(&library), vec![]);
    assert_eq!(library.in_sync, 1);
}

#[test]
fn failed_and_short_downloads_are_incomplete() {
    let walk = walk(vec![
        file(1, 0, "/failed.mkv", 10),
        file(2, 0, "/short.mkv", 10),
        file(3, 0, "/stopped.mkv", 10),
    ]);
    let mut input = inputs(&walk, |_| {});
    input.queue.push(queued(1, "failed"));
    input.completed.push(done(2, "short.mkv", 10));
    input.unfinished.push(Download {
        status: "in_progress".to_string(),
        ..done(3, "stopped.mkv", 10)
    });
    let library = compare(input, disk(&[("/dl/short.mkv", 4)]));
    let rows: Vec<_> = library
        .rows
        .iter()
        .map(|r| {
            (
                r.file_id.as_ref().unwrap().number().unwrap(),
                r.kind,
                r.reason.unwrap(),
                r.fix.unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        vec![
            (1, Kind::Incomplete, "queue_failed", Fix::Requeue),
            (2, Kind::Incomplete, "wrong_size", Fix::Requeue),
            (3, Kind::Incomplete, "stopped", Fix::Download),
        ]
    );
}

#[test]
fn a_failed_check_is_listed_until_it_is_queued_again() {
    let walk = walk(vec![
        file(1, 0, "/bad.mkv", 10),
        file(2, 0, "/queued.mkv", 10),
    ]);
    let mut input = inputs(&walk, |_| {});
    input.completed = vec![done(1, "bad.mkv", 10), done(2, "queued.mkv", 10)];
    input.problems = vec![problem(1, "mismatch", false), problem(2, "mismatch", true)];
    let library = compare(input, disk(&[("/dl/bad.mkv", 10), ("/dl/queued.mkv", 10)]));
    assert_eq!(kinds(&library), vec![(Kind::FailedCheck, Some(1))]);
    assert_eq!(library.rows[0].reason, Some("mismatch"));
    assert_eq!(library.rows[0].fix, Some(Fix::Requeue));
}

#[test]
fn a_put_io_copy_that_is_gone_is_listed_only_with_delete_after_download_off() {
    let walk = walk(vec![]);
    let gone = |delete_after: bool| {
        let mut input = inputs(&walk, |d| d.delete_after_download = delete_after);
        input.completed.push(done(1, "a.mkv", 10));
        compare(input, disk(&[("/dl/a.mkv", 10)]))
    };
    let library = gone(false);
    assert_eq!(kinds(&library), vec![(Kind::GoneFromPutio, Some(1))]);
    // Nothing putio-sync can do about it: no fix
    assert_eq!(library.rows[0].fix, None);
    assert_eq!(library.rows[0].path, "/dl/a.mkv");
    assert_eq!(kinds(&gone(true)), vec![]);
}

#[test]
fn gone_from_put_io_needs_a_whole_listing_a_local_copy_and_no_other_cause() {
    let rows = |walk: &FileWalk, change: &dyn Fn(&mut Inputs<'_>), on_disk: bool| {
        let mut input = inputs(walk, |_| {});
        input.completed.push(done(1, "a.mkv", 10));
        change(&mut input);
        let files: &[(&str, u64)] = if on_disk { &[("/dl/a.mkv", 10)] } else { &[] };
        kinds(&compare(input, disk(files)))
    };
    let whole = walk(vec![]);
    assert_eq!(rows(&whole, &|_| {}, true).len(), 1);
    // The local copy went too (an *arr import that moved it)
    assert_eq!(rows(&whole, &|_| {}, false), vec![]);
    // The storage free-up deleted it
    assert_eq!(
        rows(
            &whole,
            &|i| {
                i.freed.insert(1.into());
            },
            true
        ),
        vec![]
    );
    // A re-download is queued
    assert_eq!(
        rows(&whole, &|i| i.queue.push(queued(1, "pending")), true),
        vec![]
    );
    // The listing was cut short, or a folder failed to list
    let mut cut = walk(vec![]);
    cut.complete = false;
    assert_eq!(rows(&cut, &|_| {}, true), vec![]);
    let mut failed = walk(vec![]);
    failed.errors.push(putio_sync_client::WalkError {
        folder_id: 5.into(),
        path: "/X".to_string(),
        error: "boom".to_string(),
    });
    let library = {
        let mut input = inputs(&failed, |_| {});
        input.completed.push(done(1, "a.mkv", 10));
        compare(input, disk(&[("/dl/a.mkv", 10)]))
    };
    assert!(!library.complete);
    assert_eq!(kinds(&library), vec![]);
}

#[test]
fn a_copy_left_on_put_io_is_offered_for_deletion_only_when_it_is_safe() {
    let walk = walk(vec![file(1, 0, "/a.mkv", 10)]);
    let rows = |delete_after: bool, change: &dyn Fn(&mut Inputs<'_>), local: u64| {
        let mut input = inputs(&walk, |d| d.delete_after_download = delete_after);
        input.completed.push(done(1, "a.mkv", 10));
        change(&mut input);
        compare(input, disk(&[("/dl/a.mkv", local)]))
    };
    let library = rows(true, &|_| {}, 10);
    assert_eq!(kinds(&library), vec![(Kind::LeftOnPutio, Some(1))]);
    assert_eq!(library.rows[0].fix, Some(Fix::DeletePutio));
    // Delete after download is off: keeping the copy is what was asked for
    assert_eq!(kinds(&rows(false, &|_| {}, 10)), vec![]);
    // The pipeline still holds the delete back
    assert_eq!(
        kinds(&rows(
            true,
            &|i| {
                i.deferred.insert(1.into());
            },
            10
        )),
        vec![]
    );
    // Stream mode keeps it
    assert_eq!(
        kinds(&rows(
            true,
            &|i| {
                i.streamed.insert(1.into());
            },
            10
        )),
        vec![]
    );
    // A re-download is queued
    assert_eq!(
        kinds(&rows(true, &|i| i.queue.push(queued(1, "pending")), 10)),
        vec![]
    );
    // The local copy is not whole: that is the row, and it is not a delete
    let short = rows(true, &|_| {}, 4);
    assert_eq!(kinds(&short), vec![(Kind::Incomplete, Some(1))]);
}

#[test]
fn shared_and_arr_files_are_never_offered_for_deletion() {
    let mut shared = folder(10, 0, "/Shared");
    shared.is_shared = true;
    let walk = walk(vec![
        shared,
        file(1, 10, "/Shared/a.mkv", 10),
        folder(40, 0, "/Arr"),
        file(2, 40, "/Arr/movie.mkv", 10),
    ]);
    let mut input = inputs(&walk, |d| d.delete_after_download = true);
    input.completed = vec![
        Download {
            local_path: "/dl/Shared/a.mkv".to_string(),
            ..done(1, "a.mkv", 10)
        },
        Download {
            local_path: "/dl/Arr/movie.mkv".to_string(),
            ..done(2, "movie.mkv", 10)
        },
    ];
    input.arr.push(arr("aa", ArrState::Done, Some(40), 60));
    let library = compare(
        input,
        disk(&[("/dl/Shared/a.mkv", 10), ("/dl/Arr/movie.mkv", 10)]),
    );
    assert_eq!(kinds(&library), vec![]);
    assert_eq!(library.in_sync, 2);
}

#[test]
fn a_per_folder_delete_after_download_rule_decides_for_its_folder() {
    let walk = walk(vec![]);
    let mut input = inputs(&walk, |d| {
        d.rules.push(FolderRule {
            path: "Keep".to_string(),
            delete_after_download: Some(false),
            ..FolderRule::default()
        });
        d.delete_after_download = true;
    });
    input.completed = vec![
        Download {
            local_path: "/dl/Keep/a.mkv".to_string(),
            ..done(1, "a.mkv", 10)
        },
        done(2, "b.mkv", 10),
    ];
    let library = compare(input, disk(&[("/dl/Keep/a.mkv", 10), ("/dl/b.mkv", 10)]));
    assert_eq!(kinds(&library), vec![(Kind::GoneFromPutio, Some(1))]);
}

#[test]
fn an_arr_item_is_waiting_only_when_done_long_ago_and_still_on_disk() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().to_path_buf();
    std::fs::create_dir_all(target.join("radarr/out-old")).unwrap();
    std::fs::create_dir_all(target.join("radarr/out-new")).unwrap();
    std::fs::create_dir_all(target.join("radarr/out-busy")).unwrap();
    let walk = walk(vec![]);
    let mut input = inputs(&walk, |d| d.target_directory = target.clone());
    input.arr = vec![
        arr("old", ArrState::Done, None, ARR_WAIT_SECS + 60),
        // Finished a moment ago: the *arr has not had its turn
        arr("new", ArrState::Done, None, 60),
        // Still downloading
        arr("busy", ArrState::Local, None, ARR_WAIT_SECS + 60),
        // Imported and moved away: nothing left where it was put
        arr("moved", ArrState::Done, None, ARR_WAIT_SECS + 60),
    ];
    input.arr_servers = vec![ArrServer {
        kind: ArrKind::Radarr,
        name: None,
        url: "http://radarr:7878/".to_string(),
        api_key: None,
        category: None,
    }];
    let library = compare(input, disk(&[]));
    assert_eq!(library.rows.len(), 1, "{:?}", library.rows);
    let row = &library.rows[0];
    assert_eq!(row.key, "arr_waiting:old");
    assert_eq!(row.fix, Some(Fix::OpenArr));
    assert_eq!(
        row.url.as_deref(),
        Some("http://radarr:7878/activity/queue")
    );
    assert_eq!(row.app.as_deref(), Some("Radarr"));
    assert_eq!(library.counts.arr_waiting, 1);
    // A note, not a warning
    assert_eq!(library.counts.warnings(), 0);
}

#[test]
fn the_arr_app_is_only_named_when_it_is_certain() {
    let server = |kind, category: Option<&str>| ArrServer {
        kind,
        name: None,
        url: "http://x".to_string(),
        api_key: None,
        category: category.map(str::to_string),
    };
    let two = vec![
        server(ArrKind::Radarr, None),
        server(ArrKind::Sonarr, Some("shows")),
    ];
    assert_eq!(
        arr_server("shows", &two).map(|s| s.kind),
        Some(ArrKind::Sonarr)
    );
    assert_eq!(
        arr_server("radarr", &two).map(|s| s.kind),
        Some(ArrKind::Radarr)
    );
    assert_eq!(
        arr_server("tv-sonarr", &two).map(|s| s.kind),
        Some(ArrKind::Sonarr)
    );
    assert!(arr_server("other", &two).is_none());
    let radarrs = vec![server(ArrKind::Radarr, None), server(ArrKind::Radarr, None)];
    assert!(arr_server("radarr", &radarrs).is_none());
    assert!(arr_server("radarr", &[]).is_none());
}

#[test]
fn rows_are_capped_per_kind_and_the_counts_are_not() {
    let files = (1..=MAX_ROWS_PER_KIND as i64 + 5)
        .map(|id| file(id, 0, &format!("/f{id}.mkv"), 10))
        .collect();
    let walk = walk(files);
    let library = compare(inputs(&walk, |_| {}), disk(&[]));
    assert_eq!(library.rows.len(), MAX_ROWS_PER_KIND);
    assert_eq!(library.counts.not_downloaded, MAX_ROWS_PER_KIND as u64 + 5);
    assert!(library.truncated);
}

#[test]
fn forgetting_rows_lowers_the_counts() {
    let walk = walk(vec![file(1, 0, "/a.mkv", 10), file(2, 0, "/b.mkv", 10)]);
    let library = compare(inputs(&walk, |_| {}), disk(&[]));
    let next = library.without(&HashSet::from(["not_downloaded:1".to_string()]));
    assert_eq!(kinds(&next), vec![(Kind::NotDownloaded, Some(2))]);
    assert_eq!(next.counts.not_downloaded, 1);
    assert!(next.row("not_downloaded:2").is_some());
}

#[test]
fn the_grace_period_is_two_syncs_and_at_least_a_quarter_hour() {
    assert_eq!(grace_secs(300), 900);
    assert_eq!(grace_secs(3600), 7200);
}
