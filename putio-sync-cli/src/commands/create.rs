//! Create command implementation

use anyhow::{Context, Result};
use putio_sync_client::{Feature, NewTransfer, Provider, RemoteId, Transfer};
use putio_sync_core::t;
use putio_sync_file_manager::TorrentWatcher;
use std::path::PathBuf;
use tracing::{debug, info};

/// Execute create command
///
/// Adds torrents from magnet links or .torrent files to the provider `--provider` names,
/// or to the default one (feature 071)
pub async fn execute_create(
    sources: Vec<String>,
    watch: Vec<PathBuf>,
    parent_id: Option<i64>,
    daemon: bool,
    interval: u64,
    provider: Option<String>,
    config_path: Option<PathBuf>,
) -> Result<()> {
    info!("Starting create command");

    // Validate arguments
    if sources.is_empty() && watch.is_empty() {
        anyhow::bail!("No sources or watch directories specified. Provide torrent files, magnet links, or watch directories.");
    }

    // Every source is checked before signing in, so a typo in the last one sends nothing
    check_sources(&sources)?;

    let (config, path) = super::config_and_path(config_path)?;
    // Saving into a folder needs a provider with folders
    let needs: &[Feature] = if parent_id.is_some_and(|id| id != 0) {
        &[Feature::Folders]
    } else {
        &[]
    };
    let all = super::provider_for(&config, Some(&path), provider.as_deref(), needs).await?;
    let parent = parent_id.map(RemoteId::from);
    let client = putio_sync_client::choose(&*all, None, parent.as_ref())?;
    let several = all.members().is_some();

    // Process source files/links if provided
    if !sources.is_empty() {
        add_sources(client, several, &sources, parent_id).await?;
    }

    // Handle watch mode
    if !watch.is_empty() {
        if daemon {
            info!("Starting daemon mode with watch directories: {:?}", watch);
            watch_daemon(client, &watch, parent_id, interval).await?;
        } else {
            info!("Processing watch directories once: {:?}", watch);
            process_watch_directories(client, several, &watch, parent_id).await?;
        }
    }

    Ok(())
}

/// Add sources (torrent files or magnet links)
async fn add_sources(
    client: &dyn Provider,
    several: bool,
    sources: &[String],
    parent_id: Option<i64>,
) -> Result<()> {
    info!("Adding {} source(s)", sources.len());

    for source in sources {
        debug!("Processing source: {}", source);

        // Detect if source is a file or magnet link
        if is_magnet_link(source) {
            add_magnet_link(client, several, source, parent_id).await?;
        } else {
            // `check_sources` took it for a .torrent file; one that went away since
            // fails to be read
            add_torrent_file(client, several, source, parent_id).await?;
        }
    }

    Ok(())
}

/// Refuse the first source that is neither a magnet link nor a .torrent file on disk
fn check_sources(sources: &[String]) -> Result<()> {
    sources.iter().try_for_each(|source| check_source(source))
}

/// What is wrong with `source`, in the words of what it looks like: a .torrent file that
/// is not there, a folder, a file of another kind, or nothing this command takes
fn check_source(source: &str) -> Result<()> {
    if is_magnet_link(source) {
        return Ok(());
    }
    let path = std::path::Path::new(source);
    let torrent = has_torrent_extension(path);
    if path.is_dir() {
        anyhow::bail!(
            "{} is a folder. Use --watch \"{}\" to add the .torrent files in it",
            path.display(),
            path.display()
        );
    }
    match (path.exists(), torrent) {
        (true, true) => Ok(()),
        (true, false) => anyhow::bail!("{} is not a .torrent file", path.display()),
        (false, true) => anyhow::bail!("File not found: {}", path.display()),
        (false, false) => anyhow::bail!(
            "Invalid source: '{}'. Must be a magnet link (magnet:?...) or .torrent file",
            source
        ),
    }
}

/// `.torrent`, in any case
fn has_torrent_extension(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("torrent"))
}

/// Check if a string is a magnet link
fn is_magnet_link(s: &str) -> bool {
    s.starts_with("magnet:?")
}

/// Add a magnet link
async fn add_magnet_link(
    client: &dyn Provider,
    several: bool,
    magnet: &str,
    parent_id: Option<i64>,
) -> Result<()> {
    info!("Adding magnet link");
    debug!("Magnet: {}", magnet);

    let transfer = client
        .add_transfer(NewTransfer::link(magnet, parent_id.map(RemoteId::from)))
        .await
        .context("Failed to add magnet link")?;
    print_added(client, several, &transfer, parent_id);
    Ok(())
}

/// Add a .torrent file
async fn add_torrent_file(
    client: &dyn Provider,
    several: bool,
    file_path: &str,
    parent_id: Option<i64>,
) -> Result<()> {
    let path = std::path::Path::new(file_path);
    info!("Adding .torrent file: {}", path.display());

    let bytes =
        std::fs::read(path).with_context(|| format!("Failed to read {}", path.display()))?;
    let filename = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file.torrent".into());
    let transfer = client
        .add_transfer(NewTransfer::torrent(
            &filename,
            bytes,
            parent_id.map(RemoteId::from),
        ))
        .await
        .context("Failed to upload .torrent file")?;
    print_added(client, several, &transfer, parent_id);
    Ok(())
}

/// What was added, and where; the provider is named when several are in use
fn print_added(client: &dyn Provider, several: bool, transfer: &Transfer, parent_id: Option<i64>) {
    println!(
        "{}",
        t!(
            "✓ Transfer added: {0} (ID: {1})",
            transfer.name,
            transfer.id
        )
    );
    if several {
        println!("  {}", t!("Provider: {0}", client.name()));
    }
    println!("  {}", t!("Status: {0}", transfer.status));
    println!(
        "  {}",
        t!("Size: {0}", format_bytes(transfer.size.unwrap_or(0)))
    );
    if let Some(parent) = parent_id {
        println!("  {}", t!("Parent folder: {0}", parent));
    }
}

/// Process watch directories once
async fn process_watch_directories(
    client: &dyn Provider,
    several: bool,
    watch_dirs: &[PathBuf],
    parent_id: Option<i64>,
) -> Result<()> {
    info!("Processing watch directories");

    for dir in watch_dirs {
        if !dir.exists() {
            eprintln!(
                "{}",
                t!(
                    "Warning: Watch directory does not exist: {0}",
                    dir.display()
                )
            );
            continue;
        }

        if !dir.is_dir() {
            eprintln!("{}", t!("Warning: Not a directory: {0}", dir.display()));
            continue;
        }

        debug!("Scanning directory: {}", dir.display());

        // Find all .torrent files in the directory
        let torrent_files = find_torrent_files(dir)?;

        if torrent_files.is_empty() {
            println!("{}", t!("No .torrent files found in {0}", dir.display()));
        } else {
            println!(
                "{}",
                t!(
                    "Found {0} .torrent file(s) in {1}",
                    torrent_files.len(),
                    dir.display()
                )
            );

            for file in torrent_files {
                add_torrent_file(client, several, &file.to_string_lossy(), parent_id).await?;
            }
        }
    }

    Ok(())
}

/// Watch directories in daemon mode
async fn watch_daemon(
    client: &dyn Provider,
    watch_dirs: &[PathBuf],
    parent_id: Option<i64>,
    interval: u64,
) -> Result<()> {
    info!("Starting daemon mode with {}s interval", interval);

    // Create torrent watcher
    let watcher = TorrentWatcher::new(watch_dirs.to_vec(), parent_id, interval);

    // Run daemon (blocks until Ctrl+C)
    watcher.run_daemon(client).await?;

    Ok(())
}

/// Find all .torrent files in a directory (non-recursive)
fn find_torrent_files(dir: &PathBuf) -> Result<Vec<PathBuf>> {
    let mut torrent_files = Vec::new();

    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();

        if path.is_file() {
            if let Some(ext) = path.extension() {
                if ext == "torrent" {
                    torrent_files.push(path);
                }
            }
        }
    }

    Ok(torrent_files)
}

/// Format bytes as human-readable string
fn format_bytes(bytes: i64) -> String {
    const KB: i64 = 1024;
    const MB: i64 = KB * 1024;
    const GB: i64 = MB * 1024;
    const TB: i64 = GB * 1024;

    if bytes == 0 {
        "Unknown".to_string()
    } else if bytes >= TB {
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
    fn test_is_magnet_link() {
        assert!(is_magnet_link("magnet:?xt=urn:btih:1234567890abcdef"));
        assert!(!is_magnet_link("http://example.com/file.torrent"));
        assert!(!is_magnet_link("file.torrent"));
    }

    #[test]
    fn test_format_bytes() {
        assert_eq!(format_bytes(0), "Unknown");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024), "1.00 KB");
        assert_eq!(format_bytes(1536), "1.50 KB");
        assert_eq!(format_bytes(1048576), "1.00 MB");
        assert_eq!(format_bytes(1073741824), "1.00 GB");
        assert_eq!(format_bytes(1099511627776), "1.00 TB");
    }
}
