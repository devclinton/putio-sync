//! The Library check (feature 063) through a doctor run and a refresh

mod support;

use putio_sync_doctor::library::{Fix, Kind};
use putio_sync_doctor::{CheckId, Status};
use support::*;

#[tokio::test]
async fn a_run_reports_a_file_never_downloaded_and_keeps_the_snapshot() {
    let mut env = Env::new().await;
    env.account(200).await;
    env.transfers(&[]).await;
    env.folder(0, &[(10, "movie.mkv", 2_000_000, false)]).await;
    assert!(env.doctor.library().is_none());

    let report = env.doctor.run().await;
    let check = report.check(CheckId::Library).unwrap();
    assert_eq!(check.status, Status::Warning, "{check:?}");
    assert!(
        check.summary.starts_with("1 on Put.io not downloaded"),
        "{}",
        check.summary
    );
    assert_eq!(check.items[0].key, "not_downloaded:10");

    let library = env.doctor.library().expect("the run leaves a snapshot");
    assert_eq!(library.counts.not_downloaded, 1);
    let row = library.row("not_downloaded:10").unwrap();
    assert_eq!(
        (row.kind, row.fix),
        (Kind::NotDownloaded, Some(Fix::Download))
    );

    // A refresh right after is answered from the run's snapshot
    let again = env.doctor.refresh_library().await.unwrap();
    assert_eq!(again.taken_at, library.taken_at);
}

#[tokio::test]
async fn a_refresh_lists_put_io_once_and_changes_nothing() {
    let mut env = Env::new().await;
    env.account(200).await;
    let root = env
        .folder(0, &[(10, "movie.mkv", 7, false), (20, "Shows", 0, true)])
        .await;
    let shows = env.folder(20, &[(21, "e01.mkv", 7, false)]).await;
    // Already in the download folder
    std::fs::write(env.downloads().join("movie.mkv"), b"1234567").unwrap();

    let library = env.doctor.refresh_library().await.unwrap();
    assert!(library.complete);
    assert_eq!((library.files, library.in_sync), (2, 1));
    assert_eq!(library.rows.len(), 1);
    assert_eq!(library.rows[0].key, "not_downloaded:21");
    assert_eq!(library.rows[0].path, "/Shows/e01.mkv");
    // The sign-in probe and one call per folder; no transfer list without a reason
    assert_eq!(library.putio_calls, 3);
    root.expect(1).assert_async().await;
    shows.expect(1).assert_async().await;
    // Nothing was queued or recorded
    assert!(env.db.queue().get_all().await.unwrap().is_empty());
    assert!(env.db.downloads().completed().await.unwrap().is_empty());
    assert!(env.doctor.latest().is_none());
}

#[tokio::test]
async fn a_refresh_fails_plainly_when_put_io_cannot_be_used() {
    let mut env = Env::new().await;
    env.account(401).await;
    let error = env.doctor.refresh_library().await.unwrap_err();
    assert!(error.starts_with("Put.io could not be used"), "{error}");
    assert!(env.doctor.library().is_none());
}

#[tokio::test]
async fn forgetting_a_row_needs_no_new_listing() {
    let mut env = Env::new().await;
    env.account(200).await;
    let listing = env.folder(0, &[(10, "movie.mkv", 7, false)]).await;
    env.doctor.refresh_library().await.unwrap();
    env.doctor
        .library_forget(&["not_downloaded:10".to_string()].into_iter().collect());
    let library = env.doctor.library().unwrap();
    assert!(library.rows.is_empty());
    assert_eq!(library.counts.total(), 0);
    listing.expect(1).assert_async().await;
}
