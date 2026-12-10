//! Writing the small shell scripts that stand in for ffmpeg and ffprobe.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Write an executable `/bin/sh` script called `name` in `dir`.
///
/// A child process writes the file, so this process never holds it open for writing. If it
/// did, a process another test thread starts at the same moment would briefly hold a copy
/// of that descriptor, and Linux refuses to run a file that is open for writing ("text
/// file busy").
pub fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let p = dir.join(name);
    let wrote = Command::new("/bin/sh")
        .args(["-c", r#"printf '%s' "$2" > "$1" && chmod 755 "$1""#, "sh"])
        .arg(&p)
        .arg(format!("#!/bin/sh\n{body}\n"))
        .status()
        .expect("sh runs");
    assert!(wrote.success(), "could not write {}", p.display());
    p
}
