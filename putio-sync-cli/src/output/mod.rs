//! Output formatters for list command

mod csv;
mod json;
mod table;
mod tree;

pub use csv::format_csv;
pub use json::format_json;
pub use table::format_table;
pub use tree::format_tree;

use putio_sync_client::FileEntry;
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use std::str::FromStr;

/// Output format options
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputFormat {
    /// Table format (default)
    Table,
    /// JSON format
    Json,
    /// CSV format
    Csv,
    /// Tree format
    Tree,
}

impl FromStr for OutputFormat {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "table" => Ok(Self::Table),
            "json" => Ok(Self::Json),
            "csv" => Ok(Self::Csv),
            "tree" => Ok(Self::Tree),
            _ => Err(format!("Invalid output format: {}", s)),
        }
    }
}

/// Format and output file listing
pub fn format_and_output(
    files: &[FileEntry],
    format: OutputFormat,
    output_file: Option<&Path>,
) -> io::Result<()> {
    let output = match format {
        OutputFormat::Table => format_table(files),
        OutputFormat::Json => format_json(files),
        OutputFormat::Csv => format_csv(files),
        OutputFormat::Tree => format_tree(files),
    };

    if let Some(file_path) = output_file {
        let mut file = File::create(file_path)?;
        file.write_all(output.as_bytes())?;
    } else {
        print!("{}", output);
    }

    Ok(())
}

/// How many terminal columns `s` takes: CJK characters count 2, combining marks 0
pub fn width(s: &str) -> usize {
    unicode_width::UnicodeWidthStr::width(s)
}

/// `s` followed by spaces up to `columns` terminal columns (never cut)
pub fn pad(s: &str, columns: usize) -> String {
    format!("{s}{}", " ".repeat(columns.saturating_sub(width(s))))
}

/// `s` after spaces up to `columns` terminal columns (never cut)
pub fn pad_left(s: &str, columns: usize) -> String {
    format!("{}{s}", " ".repeat(columns.saturating_sub(width(s))))
}

/// `s` cut to at most `columns` terminal columns, ending in `...` when it was cut. Cuts
/// between characters, never inside one.
pub fn truncate(s: &str, columns: usize) -> String {
    if width(s) <= columns {
        return s.to_string();
    }
    let room = columns.saturating_sub(3);
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
        if used + w > room {
            break;
        }
        used += w;
        out.push(c);
    }
    out.push_str("...");
    out
}

/// Format bytes into human-readable size
pub fn format_bytes(bytes: i64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB", "PB"];
    let mut size = bytes as f64;
    let mut unit_index = 0;

    while size >= 1024.0 && unit_index < UNITS.len() - 1 {
        size /= 1024.0;
        unit_index += 1;
    }

    if unit_index == 0 {
        format!("{} {}", size as i64, UNITS[unit_index])
    } else {
        format!("{:.2} {}", size, UNITS[unit_index])
    }
}

/// Format timestamp
pub fn format_timestamp(timestamp: &Option<String>) -> String {
    timestamp
        .as_ref()
        .map(|s| {
            // Parse ISO 8601 timestamp and format as date
            s.split('T').next().unwrap_or(s).to_string()
        })
        .unwrap_or_else(|| "-".to_string())
}

#[cfg(test)]
mod tests {
    use super::truncate;
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn a_short_string_is_left_alone() {
        assert_eq!(truncate("short", 10), "short");
        assert_eq!(truncate("exact length!", 13), "exact length!");
        assert_eq!(truncate("日本語", 6), "日本語");
    }

    #[test]
    fn a_long_ascii_string_is_cut_to_the_width() {
        assert_eq!(
            truncate("this is a very long string", 15),
            "this is a ve..."
        );
    }

    #[test]
    fn wide_characters_are_cut_whole_and_fit_the_width() {
        // Each character is two columns wide and three bytes long
        let cut = truncate("日本語のファイル名です", 10);
        assert_eq!(cut, "日本語...");
        assert!(cut.width() <= 10);
    }

    #[test]
    fn accented_names_are_cut_between_characters() {
        assert_eq!(truncate("éééééééééé", 8), "ééééé...");
    }

    #[test]
    fn a_width_under_the_ellipsis_still_returns() {
        assert_eq!(truncate("abcdef", 2), "...");
    }
}
