//! Delete command implementation

use anyhow::{Context, Result};
use chrono::NaiveDate;
use putio_sync_client::{FileEntry, RemoteId};
use putio_sync_core::config::Config;
use putio_sync_core::pattern::Pattern;
use putio_sync_core::t;
use std::io::{self, Write};
use std::path::PathBuf;
use tracing::{debug, info};

/// Execute delete command
///
/// Deletes files from Put.io with various filtering options
#[allow(clippy::too_many_arguments)]
pub async fn execute_delete(
    files: Vec<RemoteId>,
    all: bool,
    filter: Option<String>,
    recursive: bool,
    before: Option<String>,
    dry_run: bool,
    yes: bool,
    provider: Option<String>,
    config_path: Option<PathBuf>,
) -> Result<()> {
    info!("Starting delete command");
    if let Some(text) = &filter {
        super::check_filter(text)?;
    }

    let path = match config_path {
        Some(path) => path,
        None => Config::default_path()?,
    };
    let config = load_config(&path)?;
    let client = super::provider_for(&config, Some(&path), provider.as_deref(), &[]).await?;
    delete(
        &*client, files, all, filter, recursive, before, dry_run, yes,
    )
    .await
}

/// Everything after the provider is chosen: list, preview, confirm and delete
#[allow(clippy::too_many_arguments)]
async fn delete(
    client: &dyn putio_sync_client::Provider,
    files: Vec<RemoteId>,
    all: bool,
    filter: Option<String>,
    recursive: bool,
    before: Option<String>,
    dry_run: bool,
    yes: bool,
) -> Result<()> {
    // Validate arguments
    if !all && files.is_empty() {
        anyhow::bail!("Either specify file IDs or use --all flag");
    }

    // Parse date filter if provided
    let before_date = if let Some(date_str) = &before {
        Some(parse_date(date_str)?)
    } else {
        None
    };

    // Get list of files to delete
    let files_to_delete = if all {
        // Get all files from root
        debug!("Fetching all files from root");
        let response = client.list_files(RemoteId::from(0)).await?;
        filter_files(response.files, filter.as_deref(), before_date.as_ref())
    } else {
        // Get specific files by ID
        debug!("Fetching specific files: {:?}", files);
        let mut fetched_files = Vec::new();
        for file_id in &files {
            fetched_files.push(client.file(file_id.clone()).await?);
        }
        // A file named by id whose age cannot be told: say so instead of skipping it
        // quietly and reporting that there was nothing to delete
        if before_date.is_some() {
            let undated: Vec<String> = fetched_files
                .iter()
                .filter(|file| created_on(file).is_none())
                .map(|file| format!("{} ({})", file.name, file.id))
                .collect();
            if !undated.is_empty() {
                anyhow::bail!(
                    "--before cannot be applied: no readable creation date for {}. \
                     Nothing was deleted. Leave out --before to delete by id.",
                    undated.join(", ")
                );
            }
        }
        filter_files(fetched_files, filter.as_deref(), before_date.as_ref())
    };

    if files_to_delete.is_empty() {
        println!("{}", t!("No files to delete"));
        return Ok(());
    }

    // Calculate total size
    let total_size: i64 = files_to_delete.iter().map(|f| f.size).sum();

    // Display files to be deleted
    println!("\n{}", t!("Files to be deleted:"));
    println!(
        "{} {} {} {}",
        crate::output::pad(&t!("ID"), 12),
        crate::output::pad(&t!("Name"), 50),
        crate::output::pad(&t!("Size"), 15),
        t!("Type")
    );
    println!("{}", "-".repeat(90));
    for file in &files_to_delete {
        let file_type = if file.is_folder { "Folder" } else { "File" };
        println!(
            "{:<12} {} {:<15} {}",
            file.id,
            crate::output::pad(&truncate_string(&file.name, 50), 50),
            format_bytes(file.size),
            file_type
        );
    }
    println!("{}", "-".repeat(90));
    println!(
        "{}",
        t!(
            "Total: {0} file(s), {1} to be freed",
            files_to_delete.len(),
            format_bytes(total_size)
        )
    );

    // Dry run - just show what would be deleted
    if dry_run {
        println!("\n{}", t!("Dry run mode - no files were deleted"));
        return Ok(());
    }

    // Confirmation prompt (unless --yes flag is set)
    if !yes && !confirm_deletion(&files_to_delete)? {
        println!("{}", t!("Deletion cancelled"));
        return Ok(());
    }

    // Delete files
    println!("\n{}", t!("Deleting files..."));
    let mut deleted_count = 0;
    let mut deleted_size = 0i64;
    let mut errors = Vec::new();

    for file in &files_to_delete {
        print!("  {} ", t!("Deleting {0} ...", file.name));
        io::stdout().flush()?;

        // A Put.io folder is emptied first with --recursive; elsewhere a folder is
        // deleted whole (a Real-Debrid folder is its torrent)
        let putio = putio_sync_client::owner(client, &file.id)
            .ok()
            .and_then(|owner| owner.as_putio());
        let result = match (putio, file.is_folder && recursive) {
            (Some(putio), true) => match file.id.putio() {
                Ok(id) => putio.delete_folder_recursive(id).await,
                Err(e) => Err(e),
            },
            _ => client.delete_files(vec![file.id.clone()]).await,
        };

        match result {
            Ok(_) => {
                println!("✓");
                deleted_count += 1;
                deleted_size += file.size;
            }
            Err(e) => {
                println!("✗");
                errors.push(format!("Failed to delete {}: {}", file.name, e));
            }
        }
    }

    // Display summary
    println!("\n{}", "=".repeat(90));
    println!("{}", t!("Deletion Summary:"));
    println!(
        "  {}",
        t!(
            "Files deleted: {0}/{1}",
            deleted_count,
            files_to_delete.len()
        )
    );
    println!("  {}", t!("Space freed:   {0}", format_bytes(deleted_size)));

    if !errors.is_empty() {
        println!("\n{}", t!("Errors encountered:"));
        for error in &errors {
            println!("  • {}", error);
        }
        anyhow::bail!("{} file(s) failed to delete", errors.len());
    }

    println!("{}", "=".repeat(90));
    Ok(())
}

/// Load configuration from file or use default
fn load_config(path: &std::path::Path) -> Result<Config> {
    Config::load(path).context("Failed to load configuration. Run 'putio-sync login' first.")
}

/// The day a file was created, from the date part (YYYY-MM-DD) of its creation time;
/// None when the provider gave none or it does not read as a date
fn created_on(file: &FileEntry) -> Option<NaiveDate> {
    file.created_at
        .as_deref()
        .and_then(|at| at.get(..10))
        .and_then(|day| NaiveDate::parse_from_str(day, "%Y-%m-%d").ok())
}

/// Filter files based on pattern and date
fn filter_files(
    files: Vec<FileEntry>,
    pattern: Option<&str>,
    before_date: Option<&NaiveDate>,
) -> Vec<FileEntry> {
    let pattern = pattern.map(Pattern::parse);
    files
        .into_iter()
        .filter(|file| {
            // Apply the name pattern; a listing has no root path, so the name stands in
            if let Some(p) = &pattern {
                if !p.matches(&file.name, &file.name) {
                    return false;
                }
            }

            // The date filter deletes what is known to be older. A file whose date is
            // missing or cannot be read is not known to be older: it is left out.
            if let Some(date) = before_date {
                match created_on(file) {
                    Some(created) if created < *date => {}
                    Some(_) => return false,
                    None => {
                        tracing::warn!(
                            "Left out of --before: {} ({}) has no readable creation date",
                            file.name,
                            file.id
                        );
                        return false;
                    }
                }
            }

            true
        })
        .collect()
}

/// Parse date string in various formats
fn parse_date(date_str: &str) -> Result<NaiveDate> {
    // Try different date formats
    let formats = vec![
        "%Y-%m-%d", // 2026-01-15
        "%Y-%m",    // 2026-01 (interpreted as first day of month)
        "%Y/%m/%d", // 2026/01/15
        "%Y/%m",    // 2026/01
        "%Y%m%d",   // 20260115
        "%m/%d/%Y", // 01/15/2026
        "%d-%b-%Y", // 15-Jan-2026
        "%Y-%b-%d", // 2026-Jan-15
    ];

    for format in &formats {
        if let Ok(date) = NaiveDate::parse_from_str(date_str, format) {
            return Ok(date);
        }
    }

    // Try parsing year-month format and use first day of month
    if let Some((year_str, month_str)) = date_str.split_once('-') {
        if let (Ok(year), Ok(month)) = (year_str.parse::<i32>(), month_str.parse::<u32>()) {
            if let Some(date) = NaiveDate::from_ymd_opt(year, month, 1) {
                return Ok(date);
            }
        }
    }

    anyhow::bail!(
        "Invalid date format: '{}'. Expected formats: YYYY-MM-DD, YYYY-MM, YYYY/MM/DD, etc.",
        date_str
    )
}

/// Confirm deletion with user
fn confirm_deletion(files: &[FileEntry]) -> Result<bool> {
    println!();
    Ok(crate::ui::confirm(&t!(
        "Are you sure you want to delete {0} file(s)?",
        files.len()
    ))?)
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

/// Truncate string to max length with ellipsis
fn truncate_string(s: &str, max_len: usize) -> String {
    crate::output::truncate(s, max_len)
}

#[cfg(test)]
mod tests {
    use super::*;

    mod remote {
        //! `delete` against a mock Put.io: what is listed, what is deleted, and what is
        //! left alone. Nothing here talks to a real account.
        use super::super::delete;
        use mockito::{Matcher, Mock, Server, ServerGuard};
        use putio_sync_client::{PutioApiClient, RemoteId, RetryPolicy};

        fn entry(id: i64, name: &str, folder: bool, created: &str) -> String {
            format!(
                r#"{{"id":{id},"name":"{name}","size":1024,"file_type":"{}","parent_id":0,
                   "is_folder":{folder},"is_shared":false,"created_at":"{created}"}}"#,
                if folder { "FOLDER" } else { "VIDEO" }
            )
        }

        fn client(server: &ServerGuard) -> PutioApiClient {
            PutioApiClient::with_base_url("t".into(), server.url()).with_retry_policy(RetryPolicy {
                max_attempts: 1,
                ..RetryPolicy::default()
            })
        }

        async fn listing(server: &mut ServerGuard, parent: i64, entries: &[String]) -> Mock {
            server
                .mock("GET", "/files/list")
                .match_query(Matcher::UrlEncoded("parent_id".into(), parent.to_string()))
                .with_body(format!(
                    r#"{{"status":"OK","files":[{}],"parent":{{"id":{parent},"name":"p",
                       "size":0,"file_type":"FOLDER","parent_id":null,"is_folder":true}}}}"#,
                    entries.join(",")
                ))
                .create_async()
                .await
        }

        async fn details(server: &mut ServerGuard, id: i64, folder: bool) -> Mock {
            server
                .mock("GET", format!("/files/{id}").as_str())
                .with_body(format!(
                    r#"{{"status":"OK","file":{}}}"#,
                    entry(id, &format!("f{id}"), folder, "2026-01-01T00:00:00")
                ))
                .create_async()
                .await
        }

        /// One delete of exactly `ids`, answered with `status`
        async fn expect_delete(server: &mut ServerGuard, ids: &str, status: usize) -> Mock {
            server
                .mock("POST", "/files/delete")
                .match_body(Matcher::Json(serde_json::json!({ "file_ids": ids })))
                .with_status(status)
                .with_body(r#"{"status":"OK"}"#)
                .expect(1)
                .create_async()
                .await
        }

        /// Any other delete; created last, so it only catches what nothing else expects
        async fn no_other_delete(server: &mut ServerGuard) -> Mock {
            server
                .mock("POST", "/files/delete")
                .with_body(r#"{"status":"OK"}"#)
                .expect(0)
                .create_async()
                .await
        }

        fn ids(ids: &[i64]) -> Vec<RemoteId> {
            ids.iter().map(|&id| RemoteId::from(id)).collect()
        }

        #[tokio::test]
        async fn a_dry_run_deletes_nothing() {
            let mut server = Server::new_async().await;
            details(&mut server, 1, false).await;
            let other = no_other_delete(&mut server).await;

            delete(
                &client(&server),
                ids(&[1]),
                false,
                None,
                false,
                None,
                true,
                true,
            )
            .await
            .unwrap();

            other.assert_async().await;
        }

        #[tokio::test]
        async fn without_ids_or_all_it_refuses_before_asking_put_io() {
            let mut server = Server::new_async().await;
            let any = server
                .mock("GET", Matcher::Any)
                .expect(0)
                .create_async()
                .await;
            let other = no_other_delete(&mut server).await;

            let err = delete(
                &client(&server),
                vec![],
                false,
                None,
                false,
                None,
                false,
                true,
            )
            .await
            .unwrap_err()
            .to_string();

            assert!(err.contains("--all"), "{err}");
            any.assert_async().await;
            other.assert_async().await;
        }

        #[tokio::test]
        async fn all_with_a_filter_deletes_only_the_matching_files() {
            let mut server = Server::new_async().await;
            listing(
                &mut server,
                0,
                &[
                    entry(1, "a.mkv", false, "2026-01-01T00:00:00"),
                    entry(2, "b.txt", false, "2026-01-01T00:00:00"),
                ],
            )
            .await;
            let one = expect_delete(&mut server, "1", 200).await;
            let other = no_other_delete(&mut server).await;

            let filter = Some("*.mkv".to_string());
            delete(
                &client(&server),
                vec![],
                true,
                filter,
                false,
                None,
                false,
                true,
            )
            .await
            .unwrap();

            one.assert_async().await;
            other.assert_async().await;
        }

        #[tokio::test]
        async fn a_named_file_without_a_date_refuses_before_and_deletes_nothing() {
            let mut server = Server::new_async().await;
            server
                .mock("GET", "/files/7")
                .with_status(200)
                .with_header("content-type", "application/json")
                .with_body(
                    r#"{"status":"OK","file":{"id":7,"name":"undated.mkv","size":10,
                       "file_type":"FILE","parent_id":0,"is_folder":false,"is_shared":false}}"#,
                )
                .create_async()
                .await;
            let none = no_other_delete(&mut server).await;

            let error = delete(
                &client(&server),
                ids(&[7]),
                false,
                None,
                false,
                Some("2026-01-01".to_string()),
                false,
                true,
            )
            .await
            .unwrap_err()
            .to_string();

            assert!(error.contains("undated.mkv"), "{error}");
            none.assert_async().await;
        }

        #[tokio::test]
        async fn all_before_a_date_deletes_only_older_files() {
            let mut server = Server::new_async().await;
            listing(
                &mut server,
                0,
                &[
                    entry(1, "old.mkv", false, "2025-06-01T00:00:00"),
                    entry(2, "new.mkv", false, "2026-06-01T00:00:00"),
                ],
            )
            .await;
            let old = expect_delete(&mut server, "1", 200).await;
            let other = no_other_delete(&mut server).await;

            let before = Some("2026-01-01".to_string());
            delete(
                &client(&server),
                vec![],
                true,
                None,
                false,
                before,
                false,
                true,
            )
            .await
            .unwrap();

            old.assert_async().await;
            other.assert_async().await;
        }

        #[tokio::test]
        async fn recursive_empties_a_folder_before_deleting_it() {
            let mut server = Server::new_async().await;
            details(&mut server, 10, true).await;
            listing(
                &mut server,
                10,
                &[entry(11, "inside.mkv", false, "2026-01-01T00:00:00")],
            )
            .await;
            let child = expect_delete(&mut server, "11", 200).await;
            let folder = expect_delete(&mut server, "10", 200).await;
            let other = no_other_delete(&mut server).await;

            delete(
                &client(&server),
                ids(&[10]),
                false,
                None,
                true,
                None,
                false,
                true,
            )
            .await
            .unwrap();

            child.assert_async().await;
            folder.assert_async().await;
            other.assert_async().await;
        }

        #[tokio::test]
        async fn without_recursive_a_folder_is_deleted_whole_without_listing() {
            let mut server = Server::new_async().await;
            details(&mut server, 10, true).await;
            let list = server
                .mock("GET", "/files/list")
                .match_query(Matcher::Any)
                .expect(0)
                .create_async()
                .await;
            let folder = expect_delete(&mut server, "10", 200).await;
            let other = no_other_delete(&mut server).await;

            delete(
                &client(&server),
                ids(&[10]),
                false,
                None,
                false,
                None,
                false,
                true,
            )
            .await
            .unwrap();

            list.assert_async().await;
            folder.assert_async().await;
            other.assert_async().await;
        }

        #[tokio::test]
        async fn one_failed_delete_still_tries_the_rest_and_is_an_error() {
            let mut server = Server::new_async().await;
            for id in 1..=3 {
                details(&mut server, id, false).await;
            }
            let first = expect_delete(&mut server, "1", 200).await;
            let failed = expect_delete(&mut server, "2", 500).await;
            let third = expect_delete(&mut server, "3", 200).await;
            let other = no_other_delete(&mut server).await;

            let err = delete(
                &client(&server),
                ids(&[1, 2, 3]),
                false,
                None,
                false,
                None,
                false,
                true,
            )
            .await
            .unwrap_err()
            .to_string();

            assert!(err.contains("1 file(s) failed"), "{err}");
            first.assert_async().await;
            failed.assert_async().await;
            third.assert_async().await;
            other.assert_async().await;
        }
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
    fn test_truncate_string() {
        assert_eq!(truncate_string("short", 10), "short");
        assert_eq!(truncate_string("exact length!", 13), "exact length!");
        assert_eq!(
            truncate_string("this is a very long string", 15),
            "this is a ve..."
        );
    }

    #[test]
    fn a_long_name_outside_ascii_is_cut_between_characters() {
        let name = "これは非常に長い日本語のファイル名で、表の列に収まらないので切り詰める必要があります.mkv";
        let cut = truncate_string(name, 40);
        assert!(cut.ends_with("..."));
        assert!(name.starts_with(cut.trim_end_matches("...")));
    }

    #[test]
    fn test_parse_date() {
        assert!(parse_date("2026-01-15").is_ok());
        assert!(parse_date("2026-01").is_ok());
        assert!(parse_date("2026/01/15").is_ok());
        assert!(parse_date("01/15/2026").is_ok());
        assert!(parse_date("invalid").is_err());
    }

    #[test]
    fn test_filter_files_with_pattern() {
        let files = vec![
            FileEntry {
                id: 1.into(),
                name: "file1.txt".to_string(),
                size: 1024,
                file_type: "FILE".to_string(),
                parent_id: Some(0.into()),
                content_type: Some("text/plain".to_string()),
                created_at: Some("2025-01-01T00:00:00Z".to_string()),
                first_accessed_at: None,
                is_folder: false,
                is_shared: false,
                screenshot: None,
                opensubtitles_hash: None,
                crc32: None,
                extension: Some("txt".to_string()),
                sort_by: None,
            },
            FileEntry {
                id: 2.into(),
                name: "file2.mkv".to_string(),
                size: 2048,
                file_type: "VIDEO".to_string(),
                parent_id: Some(0.into()),
                content_type: Some("video/x-matroska".to_string()),
                created_at: Some("2025-01-02T00:00:00Z".to_string()),
                first_accessed_at: None,
                is_folder: false,
                is_shared: false,
                screenshot: None,
                opensubtitles_hash: None,
                crc32: None,
                extension: Some("mkv".to_string()),
                sort_by: None,
            },
        ];

        let filtered = filter_files(files.clone(), Some("*.txt"), None);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "file1.txt");

        let filtered = filter_files(files, Some("*.mkv"), None);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "file2.mkv");
    }

    #[test]
    fn test_filter_files_with_date() {
        let files = vec![
            FileEntry {
                id: 1.into(),
                name: "old_file.txt".to_string(),
                size: 1024,
                file_type: "FILE".to_string(),
                parent_id: Some(0.into()),
                content_type: Some("text/plain".to_string()),
                created_at: Some("2024-12-01T00:00:00Z".to_string()),
                first_accessed_at: None,
                is_folder: false,
                is_shared: false,
                screenshot: None,
                opensubtitles_hash: None,
                crc32: None,
                extension: Some("txt".to_string()),
                sort_by: None,
            },
            FileEntry {
                id: 2.into(),
                name: "new_file.txt".to_string(),
                size: 2048,
                file_type: "FILE".to_string(),
                parent_id: Some(0.into()),
                content_type: Some("text/plain".to_string()),
                created_at: Some("2025-02-01T00:00:00Z".to_string()),
                first_accessed_at: None,
                is_folder: false,
                is_shared: false,
                screenshot: None,
                opensubtitles_hash: None,
                crc32: None,
                extension: Some("txt".to_string()),
                sort_by: None,
            },
        ];

        let before = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let filtered = filter_files(files, None, Some(&before));
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].name, "old_file.txt");
    }

    fn dated(id: i64, created_at: Option<&str>) -> FileEntry {
        FileEntry {
            id: id.into(),
            name: format!("f{id}.txt"),
            size: 1,
            file_type: "FILE".to_string(),
            parent_id: Some(0.into()),
            content_type: None,
            created_at: created_at.map(str::to_string),
            first_accessed_at: None,
            is_folder: false,
            is_shared: false,
            screenshot: None,
            opensubtitles_hash: None,
            crc32: None,
            extension: None,
            sort_by: None,
        }
    }

    /// `--before` deletes what is known to be older. A file whose date is missing or
    /// cannot be read is not known to be older, so it is left out.
    #[test]
    fn a_file_without_a_readable_date_is_not_older_than_anything() {
        let before = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        for created_at in [
            None,
            Some("not a date"),
            Some("2024"),
            Some("日本語日本語"),
            Some(""),
        ] {
            let files = vec![dated(1, Some("2024-12-01T00:00:00Z")), dated(2, created_at)];

            let filtered = filter_files(files, None, Some(&before));

            let ids: Vec<String> = filtered.iter().map(|f| f.id.to_string()).collect();
            assert_eq!(ids, ["1"], "created_at {created_at:?}");
        }
    }

    #[test]
    fn a_file_created_on_the_day_itself_is_not_before_it() {
        let before = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let files = vec![
            dated(1, Some("2024-12-31T23:59:59")),
            dated(2, Some("2025-01-01T00:00:00")),
        ];

        let filtered = filter_files(files, None, Some(&before));

        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].id.to_string(), "1");
    }

    #[test]
    fn without_a_date_filter_an_undated_file_is_kept_in_the_list() {
        let filtered = filter_files(vec![dated(2, None)], None, None);
        assert_eq!(filtered.len(), 1);
    }
}
