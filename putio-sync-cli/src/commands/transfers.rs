//! Transfers command implementation

use anyhow::{Context, Result};
use putio_sync_client::RemoteId;
use putio_sync_core::t;
use serde::Serialize;
use std::path::PathBuf;
use tracing::info;

/// Transfer information for display
#[derive(Debug, Serialize)]
struct TransferDisplay {
    id: putio_sync_client::RemoteId,
    /// The provider that holds it, only when several are in use (feature 071)
    #[serde(skip_serializing_if = "Option::is_none")]
    provider: Option<&'static str>,
    name: String,
    status: String,
    size: Option<i64>,
    percent_done: Option<i32>,
    down_speed: Option<i64>,
    estimated_time: Option<i64>,
    error_message: Option<String>,
}

/// Execute transfers list subcommand: every provider's transfers, or the one
/// `--provider` names
pub async fn execute_list(
    output_format: String,
    provider: Option<String>,
    config_path: Option<PathBuf>,
) -> Result<()> {
    info!("Starting transfers list command");

    let (config, path) = super::config_and_path(config_path)?;
    let client = super::provider_for(&config, Some(&path), provider.as_deref(), &[]).await?;

    let response = client
        .list_transfers()
        .await
        .context("Failed to list transfers")?;

    let transfers: Vec<TransferDisplay> = response
        .into_iter()
        .map(|t| TransferDisplay {
            provider: super::owner_name(&*client, &t.id),
            id: t.id,
            name: t.name,
            status: t.status,
            size: t.size,
            percent_done: t.percent_done,
            down_speed: t.down_speed,
            estimated_time: t.estimated_time.filter(|&time| time > 0),
            error_message: t.error_message,
        })
        .collect();

    // Display based on output format
    match output_format.as_str() {
        "json" => display_json(&transfers)?,
        _ => display_table(&transfers)?,
    }

    Ok(())
}

/// Execute transfers cancel subcommand; each id goes to the provider that holds it
pub async fn execute_cancel(
    transfer_ids: Vec<RemoteId>,
    yes: bool,
    provider: Option<String>,
    config_path: Option<PathBuf>,
) -> Result<()> {
    info!("Starting transfers cancel command");

    if transfer_ids.is_empty() {
        anyhow::bail!("Must specify at least one transfer ID to cancel");
    }

    let (config, path) = super::config_and_path(config_path)?;
    let client = super::provider_for(&config, Some(&path), provider.as_deref(), &[]).await?;

    // Confirm deletion unless --yes flag is provided
    if !yes {
        println!(
            "{}",
            t!("This will cancel {0} transfer(s):", transfer_ids.len())
        );
        for id in &transfer_ids {
            println!("  {}", t!("- Transfer {0}", id));
        }
        if !crate::ui::confirm(&t!("Continue?"))? {
            println!("{}", t!("Cancelled"));
            return Ok(());
        }
    }

    let count = transfer_ids.len();
    client
        .cancel_transfers(transfer_ids)
        .await
        .context("Failed to cancel transfers")?;

    println!("{}", t!("Successfully cancelled {0} transfer(s)", count));

    Ok(())
}

/// Execute transfers retry subcommand; the id goes to the provider that holds it.
/// Put.io restarts the transfer; Real-Debrid adds the torrent again under a new id.
pub async fn execute_retry(
    transfer_id: RemoteId,
    provider: Option<String>,
    config_path: Option<PathBuf>,
) -> Result<()> {
    info!("Starting transfers retry command");

    let (config, path) = super::config_and_path(config_path)?;
    let client = super::provider_for(&config, Some(&path), provider.as_deref(), &[]).await?;
    putio_sync_client::require_for(
        &*client,
        &transfer_id,
        putio_sync_client::Feature::RetryTransfer,
    )?;

    let transfer = client
        .retry(transfer_id.clone())
        .await
        .context("Failed to retry transfer")?;

    if transfer.id == transfer_id {
        println!("{}", t!("Successfully retried transfer {0}", transfer_id));
    } else {
        println!(
            "{}",
            t!(
                "Successfully retried transfer {0}; it was added again as {1}",
                transfer_id,
                transfer.id
            )
        );
    }

    Ok(())
}

/// Display transfers in table format
fn display_table(transfers: &[TransferDisplay]) -> Result<()> {
    if transfers.is_empty() {
        println!("{}", t!("No active transfers"));
        return Ok(());
    }

    println!("\n{}", t!("Active Transfers"));
    println!("{}", "═".repeat(120));
    let several = transfers.iter().any(|t| t.provider.is_some());
    // As wide as the longest id: Real-Debrid's (`rd:…`) are longer than Put.io's numbers
    let w = transfers
        .iter()
        .map(|t| t.id.to_string().chars().count())
        .max()
        .unwrap_or(0)
        .max(8);
    if several {
        println!(
            "{:<w$} {:<12} {:<10} {:<50} {:>12} {:>8} {:>12} {:>8}",
            "ID", "Provider", "Status", "Name", "Size", "Progress", "Speed", "ETA"
        );
    } else {
        println!(
            "{:<w$} {:<10} {:<50} {:>12} {:>8} {:>12} {:>8}",
            "ID", "Status", "Name", "Size", "Progress", "Speed", "ETA"
        );
    }
    println!("{}", "─".repeat(120));

    for transfer in transfers {
        // Cut on characters: a byte slice panics inside a multibyte character
        let name = if transfer.name.chars().count() > 50 {
            format!("{}...", transfer.name.chars().take(47).collect::<String>())
        } else {
            transfer.name.clone()
        };

        let eta = if let Some(seconds) = transfer.estimated_time {
            format_duration(seconds)
        } else {
            "N/A".to_string()
        };

        let status_display = if let Some(ref error) = transfer.error_message {
            format!("{} ({})", transfer.status, error)
        } else {
            transfer.status.clone()
        };

        let percent_display = transfer
            .percent_done
            .map(|p| format!("{}%", p))
            .unwrap_or_else(|| "N/A".to_string());

        if let Some(provider) = transfer.provider {
            println!(
                "{:<w$} {:<12} {:<10} {:<50} {:>12} {:>7} {:>12} {:>8}",
                transfer.id.to_string(),
                provider,
                status_display,
                name,
                format_bytes(transfer.size.unwrap_or(0)),
                percent_display,
                format_speed(transfer.down_speed.unwrap_or(0) as f64),
                eta
            );
            continue;
        }
        println!(
            "{:<w$} {:<10} {:<50} {:>12} {:>7} {:>12} {:>8}",
            transfer.id.to_string(),
            status_display,
            name,
            format_bytes(transfer.size.unwrap_or(0)),
            percent_display,
            format_speed(transfer.down_speed.unwrap_or(0) as f64),
            eta
        );
    }

    println!("{}", "═".repeat(120));
    println!("{}\n", t!("Total: {0} transfer(s)", transfers.len()));

    Ok(())
}

/// Display transfers in JSON format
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

/// Format speed as human-readable string
fn format_speed(bytes_per_second: f64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    if bytes_per_second >= GB {
        format!("{:.2} GB/s", bytes_per_second / GB)
    } else if bytes_per_second >= MB {
        format!("{:.2} MB/s", bytes_per_second / MB)
    } else if bytes_per_second >= KB {
        format!("{:.2} KB/s", bytes_per_second / KB)
    } else if bytes_per_second > 0.0 {
        format!("{:.0} B/s", bytes_per_second)
    } else {
        "N/A".to_string()
    }
}

/// Format duration as human-readable string
fn format_duration(seconds: i64) -> String {
    if seconds == 0 {
        return "0s".to_string();
    }

    let hours = seconds / 3600;
    let minutes = (seconds % 3600) / 60;
    let secs = seconds % 60;

    let mut parts = Vec::new();

    if hours > 0 {
        parts.push(format!("{}h", hours));
    }
    if minutes > 0 {
        parts.push(format!("{}m", minutes));
    }
    if secs > 0 || parts.is_empty() {
        parts.push(format!("{}s", secs));
    }

    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn test_format_speed() {
        assert_eq!(format_speed(0.0), "N/A");
        assert_eq!(format_speed(512.0), "512 B/s");
        assert_eq!(format_speed(1024.0), "1.00 KB/s");
        assert_eq!(format_speed(1048576.0), "1.00 MB/s");
        assert_eq!(format_speed(1073741824.0), "1.00 GB/s");
    }

    #[test]
    fn test_format_duration() {
        assert_eq!(format_duration(0), "0s");
        assert_eq!(format_duration(30), "30s");
        assert_eq!(format_duration(60), "1m");
        assert_eq!(format_duration(90), "1m 30s");
        assert_eq!(format_duration(3600), "1h");
        assert_eq!(format_duration(3661), "1h 1m 1s");
        assert_eq!(format_duration(7265), "2h 1m 5s");
    }
}
