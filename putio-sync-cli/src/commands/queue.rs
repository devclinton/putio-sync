//! Queue command implementation

use anyhow::{Context, Result};
use putio_sync_client::RemoteId;
use putio_sync_core::config::Config;
use putio_sync_core::filter::FileFilter;
use putio_sync_core::t;
use putio_sync_db::models::{QueueItem, QueueStatus};
use putio_sync_db::pipeline::NAS_DOWNLOADS_PAUSED;
use putio_sync_db::{Database, QueueStats};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tracing::{debug, info};

/// Queue statistics for display
#[derive(Debug, Serialize)]
struct QueueStatsDisplay {
    total: i64,
    pending: i64,
    downloading: i64,
    paused: i64,
    completed: i64,
    failed: i64,
}

impl From<QueueStats> for QueueStatsDisplay {
    fn from(stats: QueueStats) -> Self {
        Self {
            total: stats.total,
            pending: stats.pending,
            downloading: stats.downloading,
            paused: stats.paused,
            completed: stats.completed,
            failed: stats.failed,
        }
    }
}

/// Execute queue list subcommand
pub async fn execute_list(
    status_filter: Option<String>,
    output_format: String,
    config_path: Option<PathBuf>,
) -> Result<()> {
    info!("Starting queue list command");

    let config = load_config(config_path.clone())?;
    let db = open_database(&config, config_path.as_deref()).await?;
    let queue_repo = db.queue();

    // Get queue items
    let items = if let Some(status) = status_filter {
        let status_enum: QueueStatus = status
            .parse()
            .map_err(|e| anyhow::anyhow!("Invalid status '{}': {}", status, e))?;

        // Get all items and filter by status
        queue_repo
            .get_all()
            .await
            .context("Failed to get queue items")?
            .into_iter()
            .filter(|item| item.status == status_enum.to_string())
            .collect()
    } else {
        queue_repo
            .get_all()
            .await
            .context("Failed to get queue items")?
    };

    // Display based on output format
    match output_format.as_str() {
        "json" => display_json(&items)?,
        _ => display_queue_table(&items)?,
    }

    Ok(())
}

/// Execute queue add subcommand
pub async fn execute_add(
    file_ids: Vec<RemoteId>,
    priority: i64,
    all: bool,
    filter: Option<String>,
    provider: Option<String>,
    config_path: Option<PathBuf>,
) -> Result<()> {
    info!("Starting queue add command");

    let (config, path) = super::config_and_path(config_path.clone())?;
    let client = super::provider_for(&config, Some(&path), provider.as_deref(), &[]).await?;
    let db = open_database(&config, config_path.as_deref()).await?;
    let queue_repo = db.queue();

    // Determine which files to add
    let files_to_add = if all || filter.is_some() {
        // List all files and filter
        let response = client
            .list_files(RemoteId::from(0))
            .await
            .context("Failed to list files")?;

        // Apply name filter if specified
        if let Some(name_pattern) = filter {
            super::check_filter(&name_pattern)?;
            let file_filter = FileFilter::new().with_name_pattern(name_pattern);
            file_filter.filter(response.files)
        } else {
            response.files
        }
    } else if !file_ids.is_empty() {
        // Get specific files
        let mut files = Vec::new();
        for file_id in file_ids {
            let file = client
                .file(file_id.clone())
                .await
                .with_context(|| format!("Failed to get file {}", file_id))?;
            files.push(file);
        }
        files
    } else {
        anyhow::bail!("Must specify either file IDs, --all, or --filter");
    };

    if files_to_add.is_empty() {
        println!("{}", t!("No files to add to queue"));
        return Ok(());
    }

    // Add files to queue
    let mut added = 0;
    for file in files_to_add {
        // Skip folders
        if file.is_folder || file.file_type == "FOLDER" {
            debug!("Skipping folder: {}", file.name);
            continue;
        }

        // A link that expires (Real-Debrid's) is asked for when the download starts
        let download_url = putio_sync_client::link_to_keep(&*client, file.id.clone())
            .await
            .with_context(|| format!("Failed to get a download link for {}", file.id))?;

        queue_repo
            .add(
                file.id.clone(),
                &file.name,
                file.size,
                &download_url,
                "",
                priority,
                QueueStatus::Pending,
            )
            .await
            .with_context(|| format!("Failed to add file {} to queue", file.id))?;

        added += 1;
        println!(
            "{}",
            t!("Added to queue: {0} (priority: {1})", file.name, priority)
        );
    }

    println!("\n{}", t!("Added {0} file(s) to download queue", added));

    Ok(())
}

/// Execute queue pause subcommand
pub async fn execute_pause(file_ids: Vec<RemoteId>, config_path: Option<PathBuf>) -> Result<()> {
    info!("Starting queue pause command");

    let config = load_config(config_path.clone())?;
    let db = open_database(&config, config_path.as_deref()).await?;

    if file_ids.is_empty() {
        // No files named: turn the Pause local downloads switch on. Rows keep their status.
        db.flags()
            .set_bool(NAS_DOWNLOADS_PAUSED, true)
            .await
            .context("Failed to turn the Pause local downloads switch on")?;
        println!(
            "{}",
            t!("Pause local downloads is on; `queue resume` turns it off")
        );
        return Ok(());
    }

    // Pending rows only. A running download belongs to the daemon's process, which this
    // one cannot stop: marking its row paused would say so while the download carries on
    let paused = db
        .queue()
        .pause_pending(&file_ids)
        .await
        .context("Failed to pause queue items")?;
    println!("{}", t!("Paused {0} queue item(s)", paused.len()));
    refused(&db, &file_ids, &paused, |status| {
        if status == QueueStatus::Downloading.to_string() {
            t!("it is downloading; pause it in the web UI, or stop every download with `queue pause` and no ids")
        } else {
            t!("it is {0}, not pending", status)
        }
    })
    .await
}

/// Execute queue resume subcommand
pub async fn execute_resume(file_ids: Vec<RemoteId>, config_path: Option<PathBuf>) -> Result<()> {
    info!("Starting queue resume command");

    let config = load_config(config_path.clone())?;
    let db = open_database(&config, config_path.as_deref()).await?;

    if file_ids.is_empty() {
        // No files named: turn the Pause local downloads switch off
        db.flags()
            .set_bool(NAS_DOWNLOADS_PAUSED, false)
            .await
            .context("Failed to turn the Pause local downloads switch off")?;
        println!("{}", t!("Pause local downloads is off"));
        return Ok(());
    }

    let resumed = db
        .queue()
        .resume_files(&file_ids)
        .await
        .context("Failed to resume queue items")?;
    println!("{}", t!("Resumed {0} queue item(s)", resumed.len()));
    refused(&db, &file_ids, &resumed, |status| {
        if status == QueueStatus::Failed.to_string() {
            t!("it is failed, not paused; `queue retry` queues it again")
        } else {
            t!("it is {0}, not paused", status)
        }
    })
    .await
}

/// Execute queue retry subcommand: failed rows go back to pending, in their old place
pub async fn execute_retry(file_ids: Vec<RemoteId>, config_path: Option<PathBuf>) -> Result<()> {
    info!("Starting queue retry command");

    let config = load_config(config_path.clone())?;
    let db = open_database(&config, config_path.as_deref()).await?;
    let queue_repo = db.queue();

    // No files named: every failed row
    let all = file_ids.is_empty();
    let file_ids = if all {
        queue_repo
            .failed()
            .await
            .context("Failed to list failed queue items")?
            .into_iter()
            .map(|item| item.file_id)
            .collect()
    } else {
        file_ids
    };
    if file_ids.is_empty() {
        println!("{}", t!("No failed items to retry"));
        return Ok(());
    }

    let retried = queue_repo
        .retry_files(&file_ids)
        .await
        .context("Failed to retry queue items")?;
    println!("{}", t!("Queued {0} failed item(s) again", retried.len()));
    if all {
        // A row that stopped being failed in between needs no word
        return Ok(());
    }
    refused(&db, &file_ids, &retried, |status| {
        t!("it is {0}, not failed", status)
    })
    .await
}

/// Say why each of `asked` that is not in `done` was left alone, and fail when there is
/// one: it is not in the queue, or `why` for the status it has
async fn refused(
    db: &Database,
    asked: &[RemoteId],
    done: &[RemoteId],
    why: impl Fn(&str) -> String,
) -> Result<()> {
    let mut seen: Vec<&RemoteId> = Vec::new();
    let mut left = 0;
    for file_id in asked.iter().filter(|id| !done.contains(id)) {
        if seen.contains(&file_id) {
            continue;
        }
        seen.push(file_id);
        let reason = match db
            .queue()
            .get_by_file_id(file_id.clone())
            .await
            .with_context(|| format!("Failed to look up file {}", file_id))?
        {
            Some(item) => why(&item.status),
            None => t!("it is not in the queue"),
        };
        eprintln!("{}", t!("File {0} was left alone: {1}", file_id, reason));
        left += 1;
    }
    if left > 0 {
        anyhow::bail!(t!(
            "{0} of {1} file(s) were left alone",
            left,
            left + done.len()
        ));
    }
    Ok(())
}

/// Execute queue remove subcommand
pub async fn execute_remove(file_ids: Vec<RemoteId>, config_path: Option<PathBuf>) -> Result<()> {
    info!("Starting queue remove command");

    if file_ids.is_empty() {
        anyhow::bail!("Must specify at least one file ID to remove");
    }

    let config = load_config(config_path.clone())?;
    let db = open_database(&config, config_path.as_deref()).await?;
    let queue_repo = db.queue();

    let mut removed = Vec::new();
    for file_id in &file_ids {
        if removed.contains(file_id) || !in_queue(&db, file_id).await? {
            continue;
        }
        queue_repo
            .remove(file_id.clone())
            .await
            .with_context(|| format!("Failed to remove file {} from queue", file_id))?;
        println!("{}", t!("Removed file {0} from queue", file_id));
        removed.push(file_id.clone());
    }

    println!("\n{}", t!("Removed {0} file(s) from queue", removed.len()));
    // A row that turned up since the look above
    refused(&db, &file_ids, &removed, |status| t!("it is {0}", status)).await
}

/// Whether `file_id` has a queue row
async fn in_queue(db: &Database, file_id: &RemoteId) -> Result<bool> {
    Ok(db
        .queue()
        .get_by_file_id(file_id.clone())
        .await
        .with_context(|| format!("Failed to look up file {}", file_id))?
        .is_some())
}

/// Execute queue clear subcommand
pub async fn execute_clear(yes: bool, config_path: Option<PathBuf>) -> Result<()> {
    info!("Starting queue clear command");

    let config = load_config(config_path.clone())?;
    let db = open_database(&config, config_path.as_deref()).await?;
    let queue_repo = db.queue();

    // Check how many completed items exist
    let items = queue_repo.get_all().await?;
    let completed_count = items
        .iter()
        .filter(|item| item.status == QueueStatus::Completed.to_string())
        .count();

    if completed_count == 0 {
        println!("{}", t!("No completed items to clear"));
        return Ok(());
    }

    // Confirm deletion unless --yes flag is provided
    if !yes {
        println!(
            "{}",
            t!(
                "This will remove {0} completed item(s) from the queue.",
                completed_count
            )
        );
        if !crate::ui::confirm(&t!("Continue?"))? {
            println!("{}", t!("Cancelled"));
            return Ok(());
        }
    }

    let cleared = queue_repo
        .clear_completed()
        .await
        .context("Failed to clear completed items")?;

    println!(
        "{}",
        t!("Cleared {0} completed item(s) from queue", cleared)
    );

    Ok(())
}

/// Execute queue priority subcommand
pub async fn execute_priority(
    file_id: RemoteId,
    priority: i64,
    config_path: Option<PathBuf>,
) -> Result<()> {
    info!("Starting queue priority command");

    let config = load_config(config_path.clone())?;
    let db = open_database(&config, config_path.as_deref()).await?;
    let queue_repo = db.queue();

    if !in_queue(&db, &file_id).await? {
        anyhow::bail!(t!("File {0} is not in the queue", file_id));
    }
    queue_repo
        .update_priority(file_id.clone(), priority)
        .await
        .with_context(|| format!("Failed to update priority for file {}", file_id))?;

    println!(
        "{}",
        t!("Updated priority for file {0} to {1}", file_id, priority)
    );

    Ok(())
}

/// Execute queue stats subcommand
pub async fn execute_stats(output_format: String, config_path: Option<PathBuf>) -> Result<()> {
    info!("Starting queue stats command");

    let config = load_config(config_path.clone())?;
    let db = open_database(&config, config_path.as_deref()).await?;
    let queue_repo = db.queue();

    let stats = queue_repo
        .get_stats()
        .await
        .context("Failed to get queue statistics")?;

    let display_stats = QueueStatsDisplay::from(stats);

    // Display based on output format
    match output_format.as_str() {
        "json" => {
            let json = serde_json::to_string_pretty(&display_stats)
                .context("Failed to serialize statistics to JSON")?;
            println!("{}", json);
        }
        _ => {
            println!("\n{}", t!("Queue Statistics"));
            println!("{}", "═".repeat(50));
            println!(
                "{}",
                t!(
                    "Total Items:          {0}",
                    format!("{:>12}", display_stats.total)
                )
            );
            println!(
                "{}",
                t!(
                    "Pending:              {0}",
                    format!("{:>12}", display_stats.pending)
                )
            );
            println!(
                "{}",
                t!(
                    "Downloading:          {0}",
                    format!("{:>12}", display_stats.downloading)
                )
            );
            println!(
                "{}",
                t!(
                    "Paused:               {0}",
                    format!("{:>12}", display_stats.paused)
                )
            );
            println!(
                "{}",
                t!(
                    "Completed:            {0}",
                    format!("{:>12}", display_stats.completed)
                )
            );
            println!(
                "{}",
                t!(
                    "Failed:               {0}",
                    format!("{:>12}", display_stats.failed)
                )
            );
            println!("{}", "═".repeat(50));
            println!();
        }
    }

    Ok(())
}

/// Load configuration from file or use default
fn load_config(config_path: Option<PathBuf>) -> Result<Config> {
    let path = config_path.unwrap_or_else(|| {
        Config::default_path().expect("Failed to determine default config path")
    });

    super::config_or_default(&path)
}

/// Open database connection
async fn open_database(config: &Config, config_path: Option<&Path>) -> Result<Database> {
    let db_path = putio_sync_core::database::prepare(config, config_path).await;
    debug!("Opening database at: {:?}", db_path);

    Database::new(&db_path)
        .await
        .context("Failed to open database")
}

/// Display queue items in table format
fn display_queue_table(items: &[QueueItem]) -> Result<()> {
    if items.is_empty() {
        println!("{}", t!("Queue is empty"));
        return Ok(());
    }

    println!("\n{}", t!("Download Queue"));
    println!("{}", "═".repeat(100));
    println!(
        "{:<8} {:<10} {:<40} {:>12} {:>8}",
        "File ID", "Status", "Filename", "Size", "Priority"
    );
    println!("{}", "─".repeat(100));

    for item in items {
        let filename = crate::output::truncate(&item.filename, 40);

        println!(
            "{:<8} {:<10} {} {:>12} {:>8}",
            item.file_id,
            item.status,
            crate::output::pad(&filename, 40),
            format_bytes(item.file_size),
            item.priority
        );
    }

    println!("{}", "═".repeat(100));
    println!("{}\n", t!("Total: {0} item(s)", items.len()));

    Ok(())
}

/// Display items in JSON format
fn display_json<T: Serialize>(data: &T) -> Result<()> {
    let json = serde_json::to_string_pretty(data).context("Failed to serialize to JSON")?;
    println!("{}", json);
    Ok(())
}

/// Format bytes as human-readable string
fn format_bytes(bytes: i64) -> String {
    const KB: i64 = 1024;
    const MB: i64 = KB * 1024;
    const GB: i64 = MB * 1024;
    const TB: i64 = GB * 1024;

    if bytes >= TB {
        format!("{:.2} TB", bytes as f64 / TB as f64)
    } else if bytes >= GB {
        format!("{:.2} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.2} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.2} KB", bytes as f64 / KB as f64)
    } else {
        format!("{} B", bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_config_file_that_does_not_parse_is_an_error_naming_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[download\nworkers = 2\n").unwrap();

        let error = load_config(Some(path.clone())).unwrap_err().to_string();

        assert!(error.contains(&path.display().to_string()), "{error}");
    }

    #[test]
    fn without_a_config_file_the_defaults_are_used() {
        let dir = tempfile::tempdir().unwrap();

        let config = load_config(Some(dir.path().join("config.toml"))).unwrap();

        assert_eq!(config.download.workers, Config::default().download.workers);
    }

    #[test]
    fn test_format_bytes() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024), "1.00 KB");
        assert_eq!(format_bytes(1536), "1.50 KB");
        assert_eq!(format_bytes(1048576), "1.00 MB");
        assert_eq!(format_bytes(1073741824), "1.00 GB");
        assert_eq!(format_bytes(1099511627776), "1.00 TB");
    }

    #[test]
    fn the_queue_table_prints_a_long_name_outside_ascii() {
        let item: QueueItem = serde_json::from_value(serde_json::json!({
            "id": 1,
            "file_id": 42,
            "filename": "これは非常に長い日本語のファイル名で、表の列に収まらないので切り詰める必要があります.mkv",
            "file_size": 1024,
            "download_url": "https://example.invalid/f",
            "relative_path": "",
            "priority": 0,
            "status": "pending",
            "created_at": "2026-01-01 00:00:00",
            "updated_at": "2026-01-01 00:00:00",
            "save_as": null,
            "fixed_path": false,
            "redownload": false,
        }))
        .unwrap();
        display_queue_table(&[item]).unwrap();
    }
}
