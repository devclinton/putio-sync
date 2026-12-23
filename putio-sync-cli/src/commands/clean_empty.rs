//! `files clean-empty`: remove empty folders from Put.io

use anyhow::{Context, Result};
use putio_sync_client::{EmptyFolderReport, FailedStep};
use putio_sync_core::cleanup::{CleanupTrigger, EmptyFolderCleanup};
use putio_sync_core::config::Config;
use putio_sync_core::t;

use std::path::PathBuf;

/// Execute the clean-empty command
///
/// Prints what a run would remove, asks unless `yes`, then removes it. With `dry_run`
/// nothing is deleted. Fails when the run fails or any folder could not be listed or
/// deleted.
pub async fn execute_clean_empty(
    dry_run: bool,
    yes: bool,
    provider: Option<String>,
    config_path: Option<PathBuf>,
) -> Result<()> {
    let path = resolve_path(config_path)?;
    let config = load_config(&path)?;
    // Put.io's alone, also with several providers in use
    let client = super::putio_for(
        &config,
        Some(&path),
        provider.as_deref(),
        &[putio_sync_client::Feature::Folders],
    )?;
    let cleanup = EmptyFolderCleanup::from_config(client.provider(), &config);
    run_clean_empty(&cleanup, dry_run, yes).await
}

/// The preview, the confirmation and the real pass, once the cleanup service exists
async fn run_clean_empty(cleanup: &EmptyFolderCleanup, dry_run: bool, yes: bool) -> Result<()> {
    let preview = cleanup.run(CleanupTrigger::Manual, true).await?;
    print_report(&preview);
    if dry_run {
        println!("\n{}", t!("Dry run mode - no folders were deleted"));
        return check_failures(&preview);
    }
    if preview.removed.is_empty() {
        return check_failures(&preview);
    }

    if !yes && !confirm(preview.removed.len())? {
        println!("{}", t!("Cleanup cancelled"));
        return Ok(());
    }

    println!("\n{}", t!("Deleting empty folders..."));
    let report = cleanup.run(CleanupTrigger::Manual, false).await?;
    print_report(&report);
    check_failures(&report)
}

fn print_report(report: &EmptyFolderReport) {
    if report.removed.is_empty() {
        println!("{}", t!("No empty folders to remove"));
    } else {
        let heading = if report.dry_run {
            "Empty folders to remove:"
        } else {
            "Removed empty folders:"
        };
        println!("\n{heading}");
        println!(
            "{} {} {}",
            crate::output::pad(&t!("ID"), 12),
            crate::output::pad(&t!("Age"), 10),
            t!("Path")
        );
        println!("{}", "-".repeat(70));
        for folder in &report.removed {
            println!(
                "{:<12} {:<10} {}",
                folder.id,
                format_age(folder.age_hours),
                folder.path
            );
        }
        println!("{}", "-".repeat(70));
    }
    // The preview says what is kept and why (feature 021); the real run would repeat it
    if report.dry_run && !report.kept.is_empty() {
        println!("\n{}", t!("Empty folders kept:"));
        for folder in &report.kept {
            println!("{:<12} {} ({})", folder.id, folder.path, folder.reason);
        }
    }
    for failure in &report.failures {
        let step = match failure.step {
            FailedStep::List => "list",
            FailedStep::Delete => "delete",
        };
        eprintln!(
            "{}",
            t!(
                "Failed to {0} {1} ({2}): {3}",
                step,
                failure.path,
                failure.id,
                failure.error
            )
        );
    }
    println!("{}", t!("Scanned {0} folders: {1} {2}, kept {3} protected, {4} too new, {5} by keep settings, {6} failed", report.scanned, if report.dry_run {
            "would remove"
        } else {
            "removed"
        }, report.removed.len(), report.kept_protected, report.kept_too_new, report.kept_by_user, report.failures.len()));
}

fn check_failures(report: &EmptyFolderReport) -> Result<()> {
    if report.failures.is_empty() {
        Ok(())
    } else {
        anyhow::bail!(
            "{} folder(s) could not be cleaned up",
            report.failures.len()
        )
    }
}

fn format_age(hours: u64) -> String {
    if hours >= 48 {
        format!("{}d", hours / 24)
    } else {
        format!("{}h", hours)
    }
}

fn confirm(count: usize) -> Result<bool> {
    println!();
    Ok(crate::ui::confirm(&t!(
        "Delete {0} empty folder(s) from Put.io?",
        count
    ))?)
}

/// The config file named, or the default one
pub(crate) fn resolve_path(config_path: Option<PathBuf>) -> Result<PathBuf> {
    match config_path {
        Some(path) => Ok(path),
        None => Ok(Config::default_path()?),
    }
}

pub(crate) fn load_config(path: &std::path::Path) -> Result<Config> {
    Config::load(path).context("Failed to load configuration. Run 'putio-sync login' first.")
}

#[cfg(test)]
mod tests {
    use super::*;

    use mockito::{Matcher, Mock, Server, ServerGuard};
    use putio_sync_client::{PutioApiClient, RetryPolicy};
    use serde_json::{json, Value};
    use std::sync::Arc;

    const OLD: &str = "2020-01-01T00:00:00";

    fn folder(id: i64, name: &str, created: &str) -> Value {
        json!({
            "id": id, "name": name, "size": 0, "file_type": "FOLDER",
            "parent_id": 0, "created_at": created, "is_folder": true
        })
    }

    fn cleanup(server: &ServerGuard, config: &Config) -> EmptyFolderCleanup {
        let client = PutioApiClient::with_base_url("t".into(), server.url()).with_retry_policy(
            RetryPolicy {
                max_attempts: 1,
                ..RetryPolicy::default()
            },
        );
        EmptyFolderCleanup::from_config(Arc::new(client), config)
    }

    async fn listing(server: &mut ServerGuard, parent: i64, files: Vec<Value>) -> Mock {
        server
            .mock("GET", format!("/files/list?parent_id={parent}").as_str())
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(
                json!({"status": "OK", "files": files, "parent": folder(parent, "p", OLD)})
                    .to_string(),
            )
            .expect_at_least(1)
            .create_async()
            .await
    }

    async fn transfers(server: &mut ServerGuard) -> Mock {
        server
            .mock("GET", "/transfers/list")
            .with_status(200)
            .with_body(r#"{"status":"OK","transfers":[]}"#)
            .expect_at_least(1)
            .create_async()
            .await
    }

    /// Root holds: 10 empty and old, 20 empty but new, 30 holds a file, 40 empty and old
    /// but protected as the watch folder
    async fn tree(server: &mut ServerGuard) -> Vec<Mock> {
        let now = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S").to_string();
        let file = json!({
            "id": 31, "name": "f.bin", "size": 5, "file_type": "VIDEO",
            "parent_id": 30, "created_at": OLD, "is_folder": false
        });
        vec![
            transfers(server).await,
            listing(
                server,
                0,
                vec![
                    folder(10, "Empty", OLD),
                    folder(20, "New", &now),
                    folder(30, "Full", OLD),
                    folder(40, "Watch", OLD),
                ],
            )
            .await,
            listing(server, 10, vec![]).await,
            listing(server, 20, vec![]).await,
            listing(server, 30, vec![file]).await,
            listing(server, 40, vec![]).await,
        ]
    }

    fn config() -> Config {
        let mut config = Config::default();
        config.watch.parent_folder_id = Some(40);
        config
    }

    async fn assert_all(mocks: &[Mock]) {
        for mock in mocks {
            mock.assert_async().await;
        }
    }

    #[tokio::test]
    async fn dry_run_never_deletes() {
        let mut server = Server::new_async().await;
        let reads = tree(&mut server).await;
        let deletes = server
            .mock("POST", "/files/delete")
            .expect(0)
            .create_async()
            .await;

        run_clean_empty(&cleanup(&server, &config()), true, true)
            .await
            .unwrap();

        assert_all(&reads).await;
        deletes.assert_async().await;
    }

    #[tokio::test]
    async fn yes_deletes_only_the_empty_old_unprotected_folder() {
        let mut server = Server::new_async().await;
        let reads = tree(&mut server).await;
        let delete = server
            .mock("POST", "/files/delete")
            .match_body(Matcher::Json(json!({"file_ids": "10"})))
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(r#"{"status":"OK"}"#)
            .expect(1)
            .create_async()
            .await;
        // Created last: only a delete that no mock above matches lands here
        let others = server
            .mock("POST", "/files/delete")
            .expect(0)
            .create_async()
            .await;

        run_clean_empty(&cleanup(&server, &config()), false, true)
            .await
            .unwrap();

        assert_all(&reads).await;
        delete.assert_async().await;
        others.assert_async().await;
    }

    #[tokio::test]
    async fn a_failed_delete_is_an_error() {
        let mut server = Server::new_async().await;
        let reads = tree(&mut server).await;
        let delete = server
            .mock("POST", "/files/delete")
            .with_status(500)
            .with_body(r#"{"status":"ERROR"}"#)
            .expect(1)
            .create_async()
            .await;

        let err = run_clean_empty(&cleanup(&server, &config()), false, true)
            .await
            .unwrap_err();

        assert!(err.to_string().contains("could not be cleaned up"), "{err}");
        assert_all(&reads).await;
        delete.assert_async().await;
    }

    #[tokio::test]
    async fn a_failed_listing_is_an_error_even_on_a_dry_run() {
        let mut server = Server::new_async().await;
        let _t = transfers(&mut server).await;
        let _root = listing(&mut server, 0, vec![folder(10, "A", OLD)]).await;
        let failing = server
            .mock("GET", "/files/list?parent_id=10")
            .with_status(500)
            .with_body(r#"{"status":"ERROR"}"#)
            .expect_at_least(1)
            .create_async()
            .await;
        let deletes = server
            .mock("POST", "/files/delete")
            .expect(0)
            .create_async()
            .await;

        let err = run_clean_empty(&cleanup(&server, &Config::default()), true, true)
            .await
            .unwrap_err();

        assert!(err.to_string().contains("could not be cleaned up"), "{err}");
        failing.assert_async().await;
        deletes.assert_async().await;
    }

    #[tokio::test]
    async fn nothing_empty_means_no_delete_and_success() {
        let mut server = Server::new_async().await;
        let file = json!({
            "id": 31, "name": "f.bin", "size": 5, "file_type": "VIDEO",
            "parent_id": 30, "created_at": OLD, "is_folder": false
        });
        let reads = vec![
            transfers(&mut server).await,
            listing(&mut server, 0, vec![folder(30, "Full", OLD)]).await,
            listing(&mut server, 30, vec![file]).await,
        ];
        let deletes = server
            .mock("POST", "/files/delete")
            .expect(0)
            .create_async()
            .await;

        run_clean_empty(&cleanup(&server, &Config::default()), false, true)
            .await
            .unwrap();

        assert_all(&reads).await;
        deletes.assert_async().await;
    }

    #[test]
    fn ages_read_in_hours_then_days() {
        assert_eq!(format_age(5), "5h");
        assert_eq!(format_age(47), "47h");
        assert_eq!(format_age(72), "3d");
    }
}
