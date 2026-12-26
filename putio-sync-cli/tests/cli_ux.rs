//! CLI output hygiene: no startup banner, the cause chain in errors, a next step for auth
//! errors, help that says which command to run, and shell completions

use assert_cmd::Command;
use assert_fs::prelude::*;
use predicates::prelude::*;

fn cli() -> Command {
    let mut cmd = Command::cargo_bin("putio-sync").unwrap();
    cmd.env_remove("PUTIO_SYNC_CONFIG");
    // The log level under test is the default, whatever the machine running it sets
    cmd.env_remove("RUST_LOG");
    cmd
}

#[test]
fn help_and_version_print_no_startup_banner() {
    for arg in ["--help", "--version"] {
        cli()
            .arg(arg)
            .assert()
            .success()
            .stderr(predicate::str::is_empty());
    }
}

/// The daemon, server and setup commands exist only in the `server` build
#[cfg(feature = "server")]
#[test]
fn help_says_what_to_run() {
    cli()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("web UI"))
        .stdout(predicate::str::contains("putio-sync daemon"))
        .stdout(predicate::str::contains("putio-sync setup"))
        .stdout(predicate::str::contains("putio-sync doctor"));
    cli()
        .args(["daemon", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Docker image runs"));
    cli()
        .args(["server", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("most people want 'daemon'"));
}

#[test]
fn no_token_error_names_the_next_step_and_shows_no_banner() {
    let dir = assert_fs::TempDir::new().unwrap();
    let config = dir.child("config.toml");
    config
        .write_str("[auth]\nauth_method = \"Token\"\n")
        .unwrap();
    cli()
        .arg("--config")
        .arg(config.path())
        .args(["files", "list"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("putio-sync login"))
        .stderr(predicate::str::contains("STARTUP DEBUG").not())
        .stderr(predicate::str::contains("Program completed").not());
}

#[test]
fn completions_print_a_script() {
    cli()
        .args(["completions", "bash"])
        .assert()
        .success()
        .stdout(predicate::str::contains("putio-sync"))
        .stderr(predicate::str::is_empty());
}

/// A one-shot command's stdout is its result alone: log lines go to stderr, so JSON output
/// parses without `--quiet`. Reading the config file is not worth a line at all.
#[test]
fn json_output_is_only_json_and_logs_go_to_stderr() {
    let dir = assert_fs::TempDir::new().unwrap();
    let config = dir.child("config.toml");
    config.write_str("[download]\nworkers = 2\n").unwrap();
    let output = cli()
        .arg("--config")
        .arg(config.path())
        .args(["queue", "list", "-o", "json"])
        .assert()
        .success()
        .stderr(predicate::str::contains("Config::load").not())
        .stderr(predicate::str::contains("TOML parsing").not())
        .get_output()
        .clone();
    let rows: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!(
            "stdout is not JSON ({e}): {}",
            String::from_utf8_lossy(&output.stdout)
        )
    });
    assert_eq!(rows, serde_json::json!([]));
    // The command's log lines are still there for a person to read
    assert!(String::from_utf8_lossy(&output.stderr).contains("INFO"));
}

/// Log lines that go to a file or a pipe are plain text unless color is asked for, by
/// `[logging] color` or by `--color`, which wins
#[test]
fn log_lines_in_a_pipe_are_colored_only_when_asked() {
    let dir = assert_fs::TempDir::new().unwrap();
    let run = |config_text: &str, args: &[&str]| -> String {
        let config = dir.child("config.toml");
        config.write_str(config_text).unwrap();
        let output = cli()
            .env_remove("NO_COLOR")
            .arg("--config")
            .arg(config.path())
            .args(args)
            .args(["queue", "list", "-o", "json"])
            .assert()
            .success()
            .get_output()
            .clone();
        assert!(
            !output.stdout.contains(&0x1b),
            "the result is never colored"
        );
        let log = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(log.contains("INFO"), "{log}");
        log
    };
    const ESC: char = '\u{1b}';
    let plain = "[download]\nworkers = 2\n";
    let always = "[download]\nworkers = 2\n[logging]\ncolor = \"always\"\n";
    assert!(!run(plain, &[]).contains(ESC), "auto, in a pipe");
    assert!(run(always, &[]).contains(ESC), "the config asks for it");
    assert!(
        run(plain, &["--color", "always"]).contains(ESC),
        "the flag asks for it"
    );
    assert!(
        !run(always, &["--color", "never"]).contains(ESC),
        "the flag wins"
    );
    assert!(
        !run(always, &["--color=auto"]).contains(ESC),
        "the flag wins"
    );
}

#[test]
fn an_unknown_color_choice_is_refused_with_the_choices() {
    cli()
        .args(["--color", "sometimes", "queue", "list"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("auto, always, never"));
}

/// A config file that does not parse still says so
#[test]
fn a_config_file_that_does_not_parse_is_still_reported() {
    let dir = assert_fs::TempDir::new().unwrap();
    let config = dir.child("config.toml");
    config.write_str("[download\nworkers = 2\n").unwrap();
    cli()
        .arg("--config")
        .arg(config.path())
        .args(["files", "list"])
        .assert()
        .stderr(predicate::str::contains("parse"));
}

/// A format a command does not have is refused when the arguments are read, before the
/// config, the database or the provider. Printing the table instead looks like a
/// result to a script that asked for JSON.
#[test]
fn an_output_format_a_list_command_does_not_have_is_refused() {
    let dir = assert_fs::TempDir::new().unwrap();
    let config = dir.child("config.toml");
    // No sign-in and no database: nothing can be asked or read
    config.write_str("[download]\nworkers = 2\n").unwrap();
    // English, whatever the machine running the tests speaks
    let cli = || {
        let mut cmd = cli();
        for name in ["PUTIO_SYNC_LANG", "LANGUAGE", "LC_ALL", "LC_MESSAGES"] {
            cmd.env_remove(name);
        }
        cmd.env("LANG", "C");
        cmd
    };
    for command in [
        &["queue", "list"][..],
        &["queue", "stats"],
        &["transfers", "list"],
    ] {
        for format in ["xml", "JSON", "csv"] {
            cli()
                .env("HOME", dir.path())
                .arg("--config")
                .arg(config.path())
                .args(command)
                .args(["-o", format])
                .assert()
                .code(2)
                .stdout(predicate::str::is_empty())
                .stderr(predicate::str::contains(format))
                .stderr(predicate::str::contains("table"));
        }
    }
    assert!(
        !dir.child(".putiosync.db").path().exists(),
        "a refused command opened the database"
    );
    // The formats they have still work
    for command in [&["queue", "list"][..], &["queue", "stats"]] {
        for format in ["table", "json"] {
            cli()
                .env("HOME", dir.path())
                .arg("--config")
                .arg(config.path())
                .args(command)
                .args(["--output", format])
                .assert()
                .success();
        }
    }
}
