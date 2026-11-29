//! The shipped example configs and every ```toml block in the README and the docs book load
//! and lint clean
//! (no unknown-key warnings, no parse errors).

use putio_sync_core::config_lint::lint;
use std::path::PathBuf;

fn repo_file(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

/// Unknown-key warnings only: the other lints depend on the combination of settings
fn problems(text: &str) -> Vec<String> {
    match lint(text) {
        Ok(w) => w
            .into_iter()
            .filter(|w| w.message.starts_with("Unknown key"))
            .map(|w| w.key)
            .collect(),
        Err(e) => vec![format!("does not load: {e}")],
    }
}

#[test]
fn example_config_files_load_clean() {
    for name in ["config.example.toml", "example-config.toml"] {
        let found = problems(&repo_file(name));
        assert!(found.is_empty(), "{name}: {found:?}");
    }
}

/// README.md and every page of the docs book (`site/book/src`), as paths from the
/// repository root
fn doc_pages() -> Vec<String> {
    fn walk(dir: &std::path::Path, rel: &str, out: &mut Vec<String>) {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .unwrap_or_else(|e| panic!("read {}: {e}", dir.display()))
            .map(|e| e.unwrap())
            .collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = format!("{rel}/{name}");
            if entry.path().is_dir() {
                walk(&entry.path(), &path, out);
            } else if name.ends_with(".md") {
                out.push(path);
            }
        }
    }
    let mut out = vec!["README.md".to_string()];
    let book = "site/book/src";
    walk(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join(book),
        book,
        &mut out,
    );
    out
}

/// Feature 065 moved the manual out of the README into the book, so its ```toml blocks
/// are checked there
#[test]
fn docs_toml_blocks_load_clean() {
    let pages = doc_pages();
    assert!(pages.len() > 20, "found only {pages:?}");
    let mut bad = Vec::new();
    let mut blocks = 0;
    for page in &pages {
        let text = repo_file(page);
        let mut block: Option<(usize, String)> = None;
        for (n, line) in text.lines().enumerate() {
            match (&mut block, line.trim()) {
                (None, "```toml") => block = Some((n + 1, String::new())),
                (Some((start, text)), "```") => {
                    blocks += 1;
                    let found = problems(text);
                    if !found.is_empty() {
                        bad.push(format!("{page} line {start}: {found:?}"));
                    }
                    block = None;
                }
                (Some((_, text)), l) => {
                    text.push_str(l);
                    text.push('\n');
                }
                _ => {}
            }
        }
    }
    assert!(blocks > 30, "only {blocks} toml blocks found");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
