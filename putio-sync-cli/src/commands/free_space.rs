//! `files free-space`: delete the oldest Put.io files that are already downloaded until
//! `[storage] target_free_percent` is free (feature 033)

use super::clean_empty::{load_config, resolve_path};
use crate::output::format_bytes;
use crate::services::Services;
use anyhow::{Context, Result};
use putio_sync_core::config::Config;
use putio_sync_core::t;
use putio_sync_db::Database;
use putio_sync_storage::{FreeResult, Plan, StorageService, Trigger};

use std::path::PathBuf;
use std::sync::Arc;

/// Execute the free-space command
///
/// Prints the preview, asks unless `yes`, then deletes exactly the previewed files. With
/// `dry_run` nothing is deleted. Fails when any file could not be deleted.
pub async fn execute_free_space(
    dry_run: bool,
    yes: bool,
    provider: Option<String>,
    config_path: Option<PathBuf>,
) -> Result<()> {
    let resolved = resolve_path(config_path.clone())?;
    let config = load_config(&resolved)?;
    // A provider without a storage quota (Real-Debrid) has nothing to free: say so and
    // what it limits instead (feature 071)
    let chosen = match provider.as_deref() {
        Some(name) => name,
        None => config.provider.info()?.name,
    };
    if chosen != putio_sync_client::DEFAULT_PROVIDER {
        let client = super::provider_for(&config, Some(&resolved), Some(chosen), &[]).await?;
        let usage = client.usage().await?;
        if usage.quota.is_some() {
            // A provider with storage that free-space is not written for yet
            let name = client.name();
            let label = putio_sync_client::provider_info(name).map_or(name, |info| info.label);
            return Err(super::not_available(label));
        }
        print_no_quota(client.name(), &usage);
        return Ok(());
    }
    // Written against Put.io's storage numbers and folders: Put.io's files alone
    let client = super::putio_for(
        &config,
        Some(&resolved),
        provider.as_deref(),
        &[putio_sync_client::Feature::Folders],
    )?;
    // Low-storage events go to the hooks and plugins
    let services = Services::start(&config, &resolved);
    let result = free_space(&config, client.provider(), config_path, dry_run, yes).await;
    services.finish().await;
    result
}

async fn free_space(
    config: &Config,
    client: Arc<dyn putio_sync_client::Provider>,
    config_path: Option<PathBuf>,
    dry_run: bool,
    yes: bool,
) -> Result<()> {
    // The download records decide what is safe to delete; never create the database here
    let db_path = putio_sync_core::database::prepare(config, config_path.as_deref()).await;
    anyhow::ensure!(
        db_path.is_file(),
        "No download database at {}; freeing space needs the download records",
        db_path.display()
    );
    let db = Arc::new(
        Database::new(&db_path)
            .await
            .with_context(|| format!("Could not open the database {}", db_path.display()))?,
    );
    let storage = StorageService::from_config(client, Some(db), config);

    let plan = storage.plan().await?;
    print_plan(&plan);
    if dry_run {
        println!("\n{}", t!("Dry run mode - no files were deleted"));
        return Ok(());
    }
    if plan.files.is_empty() {
        return Ok(());
    }
    if !yes && !confirm(plan.files.len(), plan.total_bytes)? {
        println!("{}", t!("Free-up cancelled"));
        return Ok(());
    }

    println!("\n{}", t!("Deleting files..."));
    let ids: Vec<putio_sync_client::RemoteId> = plan.files.iter().map(|f| f.id.clone()).collect();
    let result = storage.free(Trigger::Manual, &plan.id, &ids).await?;
    print_result(&result);
    if result.failed.is_empty() {
        Ok(())
    } else {
        anyhow::bail!("{} file(s) could not be deleted", result.failed.len())
    }
}

/// What a provider without a storage quota has instead
fn print_no_quota(name: &str, usage: &putio_sync_client::Usage) {
    let label = putio_sync_client::provider_info(name).map_or(name, |info| info.label);
    println!(
        "{}",
        t!("{0} has no storage quota; there is nothing to free.", label)
    );
    if let (Some(active), Some(limit)) = (usage.active_transfers, usage.transfer_limit) {
        println!("  {}", t!("Active torrents: {0} of {1}", active, limit));
    }
    if let Some(days) = usage.premium_days {
        println!("  {}", t!("Premium days left: {0}", days));
    }
}

fn print_plan(plan: &Plan) {
    if plan.needed_bytes == 0 {
        println!(
            "{}",
            t!(
                "{0} free; the target ({1}) is already met",
                format_bytes(plan.free_before),
                format_bytes(plan.target_bytes)
            )
        );
        return;
    }
    if plan.files.is_empty() {
        println!("{}", t!("No files are safe to delete"));
    } else {
        println!("\n{}", t!("Files to delete, oldest first:"));
        println!(
            "{} {} {} {}",
            crate::output::pad(&t!("Size"), 10),
            crate::output::pad(&t!("ID"), 12),
            crate::output::pad(&t!("Added"), 20),
            t!("Path / local copy")
        );
        println!("{}", "-".repeat(90));
        for f in &plan.files {
            println!(
                "{:<10} {:<12} {:<20} {}",
                format_bytes(f.size),
                f.id,
                f.created_at.as_deref().unwrap_or("-"),
                f.path
            );
            println!("{:<44} {}", "", f.local_path);
        }
        println!("{}", "-".repeat(90));
    }
    println!(
        "{}",
        t!(
            "{0} files, {1}: free {2} → {3} (target {4})",
            plan.files.len(),
            format_bytes(plan.total_bytes),
            format_bytes(plan.free_before),
            format_bytes(plan.free_after),
            format_bytes(plan.target_bytes)
        )
    );
    if plan.shortfall_bytes > 0 {
        println!(
            "{}",
            t!(
                "Not enough: {0} short of the target",
                format_bytes(plan.shortfall_bytes)
            )
        );
    }
    if !plan.complete {
        println!(
            "{}",
            t!("The account could not be listed completely; some files were not considered")
        );
    }
}

fn print_result(result: &FreeResult) {
    for f in &result.deleted {
        println!("{}", t!("Deleted {0} ({1})", f.path, format_bytes(f.size)));
    }
    for s in &result.skipped {
        println!("{}", t!("Skipped {0} ({1}): {2}", s.path, s.id, s.reason));
    }
    for f in &result.failed {
        eprintln!(
            "{}",
            t!("Failed to delete {0} ({1}): {2}", f.path, f.id, f.error)
        );
    }
    println!(
        "{}",
        t!(
            "Deleted {0} files ({1}), skipped {2}, failed {3}{4}",
            result.deleted.len(),
            format_bytes(result.bytes_deleted),
            result.skipped.len(),
            result.failed.len(),
            result
                .free_after
                .map(|b| format!("; {} free now", format_bytes(b)))
                .unwrap_or_default()
        )
    );
}

fn confirm(count: usize, bytes: i64) -> Result<bool> {
    println!();
    Ok(crate::ui::confirm(&t!(
        "Delete {0} files ({1}) from Put.io?",
        count,
        format_bytes(bytes)
    ))?)
}

#[cfg(test)]
mod tests {
    //! `free_space` against a mock Put.io and a temp database: never a real account
    use super::*;
    use mockito::{Matcher, Mock, Server, ServerGuard};
    use putio_sync_client::{PutioApiClient, RetryPolicy};
    use putio_sync_db::models::DownloadStatus;
    use tempfile::TempDir;

    const GB: i64 = 1 << 30;

    struct World {
        server: ServerGuard,
        dir: TempDir,
        config: Config,
    }

    impl World {
        async fn new() -> Self {
            let server = Server::new_async().await;
            let dir = TempDir::new().unwrap();
            let mut config = Config::default();
            config.download.target_directory = dir.path().join("downloads");
            Self {
                server,
                dir,
                config,
            }
        }

        fn config_path(&self) -> PathBuf {
            self.dir.path().join("config.toml")
        }

        /// Where `free_space` looks for the database: next to the config file
        fn db_path(&self) -> PathBuf {
            self.dir.path().join(putio_sync_core::database::FILE_NAME)
        }

        fn client(&self) -> Arc<dyn putio_sync_client::Provider> {
            Arc::new(
                PutioApiClient::with_base_url("t".into(), self.server.url()).with_retry_policy(
                    RetryPolicy {
                        max_attempts: 1,
                        ..RetryPolicy::default()
                    },
                ),
            )
        }

        async fn run(&self, dry_run: bool) -> Result<()> {
            free_space(
                &self.config,
                self.client(),
                Some(self.config_path()),
                dry_run,
                true,
            )
            .await
        }

        /// 100 GB with 95 used: the default target needs files deleted
        async fn low_account(&mut self) {
            self.server
                .mock("GET", "/account/info")
                .with_body(
                    r#"{"status":"OK","info":{"user_id":1,"username":"u","mail":"m",
                       "account_active":true,"disk":{"size":107374182400,
                       "used":102005473280,"avail":5368709120}}}"#,
                )
                .create_async()
                .await;
        }

        /// `f{id}.mkv` of `size` bytes in the root, downloaded, on disk (sparse) and
        /// checked against Put.io's CRC32, so it may be deleted
        async fn verified_download(&mut self, id: i64, size: i64) {
            let file = format!(
                r#"{{"id":{id},"name":"f{id}.mkv","size":{size},"file_type":"VIDEO",
                   "parent_id":0,"is_folder":false,"is_shared":false,
                   "created_at":"2026-01-01T00:00:00"}}"#
            );
            self.server
                .mock("GET", "/files/list?parent_id=0")
                .with_body(format!(
                    r#"{{"status":"OK","files":[{file}],"parent":{{"id":0,"name":"root",
                       "size":0,"file_type":"FOLDER","parent_id":null,"is_folder":true}}}}"#
                ))
                .create_async()
                .await;
            self.server
                .mock("GET", "/transfers/list")
                .with_body(r#"{"status":"OK","transfers":[]}"#)
                .create_async()
                .await;
            self.server
                .mock("GET", format!("/files/{id}").as_str())
                .with_body(format!(r#"{{"status":"OK","file":{file}}}"#))
                .create_async()
                .await;
            std::fs::create_dir_all(&self.config.download.target_directory).unwrap();
            let path = self
                .config
                .download
                .target_directory
                .join(format!("f{id}.mkv"));
            std::fs::File::create(&path)
                .unwrap()
                .set_len(size as u64)
                .unwrap();
            let db = Database::new(self.db_path()).await.unwrap();
            let row = db
                .downloads()
                .insert(
                    id,
                    &format!("f{id}.mkv"),
                    size,
                    &path.to_string_lossy(),
                    DownloadStatus::Completed,
                )
                .await
                .unwrap();
            db.downloads()
                .set_verified(row, Some("0badc0de"), "crc32")
                .await
                .unwrap();
            db.close().await.unwrap();
        }

        async fn delete(&mut self, ids: &str, status: usize) -> Mock {
            self.server
                .mock("POST", "/files/delete")
                .match_body(Matcher::Json(serde_json::json!({ "file_ids": ids })))
                .with_status(status)
                .with_body(r#"{"status":"OK"}"#)
                .create_async()
                .await
        }

        /// Any delete at all; `expect(0)` it to show nothing was deleted
        async fn any_delete(&mut self) -> Mock {
            self.server
                .mock("POST", "/files/delete")
                .with_body(r#"{"status":"OK"}"#)
                .create_async()
                .await
        }
    }

    #[tokio::test]
    async fn without_a_database_it_refuses_and_creates_none() {
        let mut w = World::new().await;
        let account = w
            .server
            .mock("GET", Matcher::Any)
            .expect(0)
            .create_async()
            .await;
        let delete = w.any_delete().await.expect(0);

        let err = w.run(false).await.unwrap_err().to_string();

        assert!(err.contains("No download database"), "{err}");
        assert!(!w.db_path().exists(), "the database was created");
        account.assert_async().await;
        delete.assert_async().await;
    }

    #[tokio::test]
    #[cfg_attr(windows, ignore = "set_len makes real, not sparse, files on Windows")]
    async fn a_dry_run_deletes_nothing() {
        let mut w = World::new().await;
        w.low_account().await;
        w.verified_download(1, 20 * GB).await;
        let delete = w.any_delete().await.expect(0);

        w.run(true).await.unwrap();

        delete.assert_async().await;
    }

    #[tokio::test]
    #[cfg_attr(windows, ignore = "set_len makes real, not sparse, files on Windows")]
    async fn with_yes_it_deletes_exactly_the_previewed_file() {
        let mut w = World::new().await;
        w.low_account().await;
        w.verified_download(1, 20 * GB).await;
        let delete = w.delete("1", 200).await.expect(1);

        w.run(false).await.unwrap();

        delete.assert_async().await;
    }

    #[tokio::test]
    #[cfg_attr(windows, ignore = "set_len makes real, not sparse, files on Windows")]
    async fn a_failed_delete_is_an_error() {
        let mut w = World::new().await;
        w.low_account().await;
        w.verified_download(1, 20 * GB).await;
        let delete = w.delete("1", 500).await.expect(1);

        let err = w.run(false).await.unwrap_err().to_string();

        assert!(err.contains("could not be deleted"), "{err}");
        delete.assert_async().await;
    }
}
