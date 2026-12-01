//! `search`: find releases through the user's own Prowlarr or Jackett (feature 068)
//!
//! Lists what the Torznab feed in `[search]` answers. It adds nothing: adding a result,
//! with the release check and the folder choice, is on the web UI's Release search page.
//! Links are never printed (a Prowlarr link carries the server's API key); `--json` says
//! how a result would be added instead.

use super::clean_empty::{load_config, resolve_path};
use crate::output::{format_bytes, pad, pad_left};
use anyhow::{anyhow, Result};
use putio_sync_core::t;
use putio_sync_precheck::search::{Query, Release, SearchError, Torznab};
use serde::Serialize;
use std::path::PathBuf;

/// One result as `--json` prints it
#[derive(Debug, Serialize, PartialEq)]
struct Row {
    n: usize,
    title: String,
    size: Option<u64>,
    seeders: Option<u64>,
    leechers: Option<u64>,
    /// Unix seconds
    published: Option<i64>,
    indexer: Option<String>,
    /// How it would be added: magnet, hash, link, other_host or none
    via: &'static str,
    addable: bool,
}

/// Execute the search command
pub async fn execute_search(
    words: Vec<String>,
    limit: Option<usize>,
    json: bool,
    config_path: Option<PathBuf>,
) -> Result<()> {
    let mut config = load_config(&resolve_path(config_path)?)?;
    if let Some(limit) = limit {
        config.search.limit = limit.clamp(1, putio_sync_core::search::MAX_LIMIT);
    }
    let client = Torznab::new(&config.search).map_err(explain)?;
    let query = Query {
        text: words.join(" "),
        categories: Vec::new(),
    };
    anyhow::ensure!(
        !query.text.trim().is_empty(),
        "{}",
        t!("Give the words to search for")
    );
    let releases = client.search(&query).await.map_err(explain)?;
    let rows = rows(&client, &releases);
    if json {
        println!("{}", serde_json::to_string_pretty(&rows)?);
    } else {
        print!("{}", table(&rows, now()));
    }
    Ok(())
}

/// The error in words. A [`SearchError`] never holds the address or the key.
fn explain(e: SearchError) -> anyhow::Error {
    match e {
        SearchError::NotConfigured => anyhow!(
            "{}",
            t!("Release search is not set up. Set url and api_key under [search] in the config file, or in the web UI under Settings, Integrations.")
        ),
        other => anyhow!("{}", t!("The search failed: {0}", other)),
    }
}

fn rows(client: &Torznab, releases: &[Release]) -> Vec<Row> {
    releases
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let via = client.via(r);
            Row {
                n: i + 1,
                title: r.title.clone(),
                size: r.size,
                seeders: r.seeders,
                leechers: r.leechers,
                published: r.published,
                indexer: r.indexer.clone(),
                via: via.as_str(),
                addable: via.addable(),
            }
        })
        .collect()
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Age in days, or hours under a day
fn age(published: Option<i64>, now: i64) -> String {
    match published {
        Some(at) if at <= now => {
            let secs = now - at;
            if secs < 86_400 {
                t!("{0} h", secs / 3600)
            } else {
                t!("{0} d", secs / 86_400)
            }
        }
        _ => "-".to_string(),
    }
}

/// Control characters out, so a hostile title cannot move the cursor or recolour the terminal
fn clean(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

fn table(rows: &[Row], now: i64) -> String {
    if rows.is_empty() {
        return format!("{}\n", t!("No results"));
    }
    let number = |v: Option<u64>| v.map(|n| n.to_string()).unwrap_or_else(|| "-".to_string());
    let mut out = format!(
        "{} {} {} {} {} {}\n",
        pad_left("#", 3),
        pad_left(&t!("Size"), 10),
        pad_left(&t!("Seeders"), 8),
        pad_left(&t!("Age"), 7),
        pad(&t!("Indexer"), 16),
        t!("Release")
    );
    for row in rows {
        let size = row
            .size
            .map(|s| format_bytes(i64::try_from(s).unwrap_or(i64::MAX)))
            .unwrap_or_else(|| "-".to_string());
        let indexer: String = clean(row.indexer.as_deref().unwrap_or("-"))
            .chars()
            .take(16)
            .collect();
        out.push_str(&format!(
            "{} {} {} {} {} {}\n",
            pad_left(&row.n.to_string(), 3),
            pad_left(&size, 10),
            pad_left(&number(row.seeders), 8),
            pad_left(&age(row.published, now), 7),
            pad(&indexer, 16),
            clean(&row.title)
        ));
    }
    out.push_str(&format!(
        "\n{}\n",
        t!("To add one, use Release search in the web UI: it runs the release check first.")
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(n: usize, title: &str) -> Row {
        Row {
            n,
            title: title.to_string(),
            size: Some(1_500_000_000),
            seeders: Some(12),
            leechers: None,
            published: Some(1_000_000),
            indexer: Some("Indexer One".to_string()),
            via: "magnet",
            addable: true,
        }
    }

    #[test]
    fn the_table_lists_each_result_with_its_number() {
        let text = table(
            &[row(1, "Some.Release.1080p"), row(2, "Other")],
            1_000_000 + 3 * 86_400,
        );
        assert!(text.contains("Some.Release.1080p"), "{text}");
        assert!(text.contains("3 d"), "{text}");
        assert!(text.contains("12"), "{text}");
        assert!(text.contains("Indexer One"), "{text}");
        assert_eq!(
            text.lines()
                .filter(|l| l.trim_start().starts_with('2'))
                .count(),
            1
        );
    }

    #[test]
    fn no_results_says_so() {
        assert_eq!(table(&[], 0), "No results\n");
    }

    #[test]
    fn missing_fields_print_a_dash_and_ages_under_a_day_are_hours() {
        let mut r = row(1, "X");
        r.size = None;
        r.seeders = None;
        r.indexer = None;
        r.published = None;
        let text = table(&[r], 0);
        assert!(
            text.lines().nth(1).unwrap().matches('-').count() >= 4,
            "{text}"
        );
        assert_eq!(age(Some(100), 100 + 7200), "2 h");
        assert_eq!(age(Some(200), 100), "-");
    }

    #[test]
    fn control_characters_in_a_title_are_dropped() {
        let text = table(&[row(1, "Bad\u{1b}[31mTitle\r\nX")], 2_000_000);
        assert!(!text.contains('\u{1b}'), "{text:?}");
        assert!(text.contains("Bad[31mTitleX"), "{text:?}");
    }

    #[test]
    fn json_rows_hold_no_link() {
        let text = serde_json::to_string(&row(1, "X")).unwrap();
        assert!(!text.contains("link\":"), "{text}");
        assert!(!text.contains("magnet:"), "{text}");
        assert!(text.contains("\"via\":\"magnet\""), "{text}");
    }
}
