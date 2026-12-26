//! Command-line interface definitions using clap

// clap's derived parser for this many commands has a large stack frame in unoptimized
// builds only (Rust beta lints it); it runs once, at start, on the main thread's stack.
// The attribute must be on the module, since the derived impls are items of their own.
#![allow(unknown_lints, clippy::large_unopt_stack_frames)]

use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

/// Version string (will include git hash if available)
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// `--on-existing`: what to do when a file already exists at its local path
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OnExisting {
    /// Skip complete files, continue partial ones
    Resume,
    /// Download again and replace the old file once the new one is complete
    Overwrite,
    /// Keep the old file and save the new one as "name (1).ext"
    KeepBoth,
}

impl From<OnExisting> for putio_sync_core::config::ExistingFile {
    fn from(arg: OnExisting) -> Self {
        match arg {
            OnExisting::Resume => Self::Resume,
            OnExisting::Overwrite => Self::Overwrite,
            OnExisting::KeepBoth => Self::KeepBoth,
        }
    }
}

/// putio-sync - Synchronize files with Put.io
#[derive(Parser, Debug)]
#[command(
    name = "putio-sync",
    author = "Clinton Collins",
    version = VERSION,
    about = "Sync a Put.io account to this machine, with a web UI",
    long_about = "Sync a Put.io account to this machine, with a web UI.\n\
                  Also lists, downloads and manages files from the command line.",
    after_help = "Examples:\n  putio-sync daemon    run the sync, folder watcher and web UI (what the Docker image runs)\n  putio-sync setup     first-run setup in the terminal\n  putio-sync doctor    check the setup and report what is wrong"
)]
pub struct Cli {
    /// Path to config file
    #[arg(
        short = 'c',
        long = "config",
        value_name = "PATH",
        help = "Path to config file",
        env = "PUTIO_SYNC_CONFIG"
    )]
    pub config: Option<PathBuf>,

    /// Increase logging verbosity (-v, -vv, -vvv)
    #[arg(
        short = 'v',
        long = "verbose",
        action = clap::ArgAction::Count,
        help = "Increase logging verbosity"
    )]
    pub verbose: u8,

    /// Suppress all output except errors
    #[arg(
        short = 'q',
        long = "quiet",
        help = "Suppress all output except errors",
        conflicts_with = "verbose"
    )]
    pub quiet: bool,

    /// Color in log lines for this run; without it `[logging] color` decides
    #[arg(
        long = "color",
        value_name = "WHEN",
        global = true,
        help = "Color in log lines: auto (on a terminal), always or never"
    )]
    pub color: Option<putio_sync_core::logging::ColorChoice>,

    /// Language for this run (feature 060)
    #[arg(
        long = "lang",
        value_name = "CODE",
        global = true,
        help = "Language for this run, e.g. de (see 'putio-sync languages')"
    )]
    pub lang: Option<String>,

    /// Subcommand to execute
    #[command(subcommand)]
    pub command: Commands,
}

/// Available commands
#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Print a shell completion script (bash, zsh, fish, elvish, powershell)
    #[command(
        about = "Print a shell completion script",
        long_about = "Print a shell completion script to standard output, e.g. \
                      'putio-sync completions bash > /etc/bash_completion.d/putio-sync'."
    )]
    Completions {
        /// Shell to generate the script for
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },

    /// List the languages this build can show
    #[command(
        about = "List the languages this build can show",
        long_about = "List the languages this build can show, and the one in use.\n\
                      The language is picked from --lang, then PUTIO_SYNC_LANG, then \
                      [ui] language in the config file, then the system locale. \
                      Output of --json and --csv, and log files, are always English."
    )]
    Languages {
        /// Output in JSON format
        #[arg(long = "json", help = "Output in JSON format")]
        json: bool,
    },

    /// Authenticate with Put.io using OAuth token
    #[command(about = "Authenticate with Put.io using OAuth token")]
    Login {
        /// Don't save token to config file
        #[arg(
            long = "no-save",
            help = "Don't save token to config file (token is saved by default)"
        )]
        no_save: bool,

        /// Don't open browser automatically
        #[arg(long = "no-browser", help = "Don't open browser automatically")]
        no_browser: bool,

        /// Sign in to this provider (`putio` or `real-debrid`). One that is not the
        /// install's default provider is added beside it, as `[providers.<name>]`.
        #[arg(long = "provider", value_name = "NAME")]
        provider: Option<String>,

        /// Real-Debrid only: sign in with a code typed at real-debrid.com instead of a
        /// pasted API token. The token is then renewed by putio-sync.
        #[arg(long = "device")]
        device: bool,
    },

    /// File management commands
    #[command(about = "Manage files on Put.io", subcommand)]
    Files(FilesCommands),

    /// List files and folders from Put.io (deprecated: use 'files list')
    #[command(about = "List files and folders from Put.io", hide = true)]
    List {
        /// Remote folder path or ID to list
        #[arg(value_name = "PATH", help = "Remote folder path or ID [default: root]")]
        path: Option<String>,

        /// List folder by ID instead of path
        #[arg(
            short = 'i',
            long = "id",
            value_name = "ID",
            help = "List folder by ID instead of path",
            conflicts_with = "path"
        )]
        id: Option<putio_sync_client::RemoteId>,

        /// List files recursively
        #[arg(short = 'r', long = "recursive", help = "List files recursively")]
        recursive: bool,

        /// Long format with details
        #[arg(
            short = 'l',
            long = "long",
            help = "Long format with details (size, date, etc.)"
        )]
        long: bool,

        /// Filter files by name pattern
        #[arg(
            short = 'f',
            long = "filter",
            value_name = "PATTERN",
            help = "Filter files by name pattern, as in folder rules (e.g., \"*.mkv,*.mp4 -*sample*\")"
        )]
        filter: Option<String>,

        /// Filter by file type
        #[arg(
            short = 't',
            long = "type",
            value_name = "TYPE",
            help = "Filter by type (file, folder, video, audio, image, archive)"
        )]
        file_type: Option<String>,

        /// Minimum file size filter
        #[arg(
            long = "min-size",
            value_name = "SIZE",
            help = "Filter by minimum file size (e.g., 100MB, 1GB)"
        )]
        min_size: Option<String>,

        /// Maximum file size filter
        #[arg(
            long = "max-size",
            value_name = "SIZE",
            help = "Filter by maximum file size (e.g., 100MB, 1GB)"
        )]
        max_size: Option<String>,

        /// Sort by field
        #[arg(
            long = "sort",
            value_name = "FIELD",
            help = "Sort by field (name, size, date)"
        )]
        sort: Option<String>,

        /// Reverse sort order
        #[arg(long = "reverse", help = "Reverse sort order")]
        reverse: bool,

        /// Output format
        #[arg(
            short = 'o',
            long = "output",
            value_name = "FORMAT",
            default_value = "table",
            help = "Output format (table, json, csv, tree)"
        )]
        output: String,

        /// Output filename
        #[arg(
            long = "output-file",
            value_name = "FILE",
            help = "Output filename (to be used with -o). Optional"
        )]
        output_file: Option<PathBuf>,

        /// The provider to use when several are in use (feature 071)
        #[arg(
            long = "provider",
            value_name = "NAME",
            help = "Provider to use when several are in use (putio, real-debrid)"
        )]
        provider: Option<String>,
    },

    /// Download files from Put.io
    #[command(about = "Download files from Put.io")]
    Download {
        /// Specific file IDs to download
        #[arg(value_name = "FILES", help = "Specific file IDs to download")]
        files: Vec<putio_sync_client::RemoteId>,

        /// Download all files
        #[arg(
            short = 'a',
            long = "all",
            help = "Download all files",
            conflicts_with = "files"
        )]
        all: bool,

        /// Filter files by name pattern
        #[arg(
            short = 'f',
            long = "filter",
            value_name = "PATTERN",
            help = "Filter files by name pattern, as in folder rules (e.g., \"*.mkv\")"
        )]
        filter: Option<String>,

        /// Download directory
        #[arg(
            short = 'd',
            long = "dir",
            value_name = "PATH",
            help = "Download directory [default: from config]"
        )]
        dir: Option<PathBuf>,

        /// Number of concurrent workers
        #[arg(
            short = 'w',
            long = "workers",
            value_name = "N",
            help = "Number of concurrent workers [default: from config]"
        )]
        workers: Option<usize>,

        /// Ignored: Put.io does not support chunked downloads (kept so old scripts still run)
        #[arg(
            long = "chunk-size",
            value_name = "SIZE",
            hide = true,
            help = "Ignored: chunked downloads are not supported"
        )]
        chunk_size: Option<String>,

        /// Buffer size per file
        #[arg(
            long = "buffer-size",
            value_name = "SIZE",
            help = "Buffer size per file (e.g., 16MB) [default: from config]"
        )]
        buffer_size: Option<String>,

        /// Bandwidth limit in bytes per second
        #[arg(
            long = "bandwidth-limit",
            value_name = "LIMIT",
            help = "Bandwidth limit (e.g., 1MB, 5MB/s) [default: unlimited]"
        )]
        bandwidth_limit: Option<String>,

        /// Disable resume of partial downloads
        #[arg(long = "no-resume", help = "Disable resume of partial downloads")]
        no_resume: bool,

        /// What to do when a file already exists locally [default: config on_existing]
        #[arg(long = "on-existing", value_enum, conflicts_with = "skip_existing")]
        on_existing: Option<OnExisting>,

        /// Same as --on-existing resume
        #[arg(long = "skip-existing", help = "Same as --on-existing resume")]
        skip_existing: bool,

        /// Delete from Put.io after download
        #[arg(long = "delete-after", help = "Delete from Put.io after download")]
        delete_after: bool,

        /// Delete empty folders after downloading files from them
        #[arg(
            long = "delete-empty-folders",
            help = "Delete empty folders after downloading all files from them (default: true)"
        )]
        delete_empty_folders: Option<bool>,

        /// Sort order
        #[arg(
            long = "sort",
            value_name = "ORDER",
            help = "Sort order (date, name, extension, size)"
        )]
        sort: Option<String>,

        /// Reverse sort order
        #[arg(long = "reverse", help = "Reverse sort order")]
        reverse: bool,

        /// Progress style
        #[arg(
            long = "progress",
            value_name = "STYLE",
            help = "Progress style (per-file, overall, individual, rotating, none)"
        )]
        progress: Option<String>,

        /// Run in daemon mode (periodic sync)
        #[arg(long = "daemon", help = "Run in daemon mode (periodic sync)")]
        daemon: bool,

        /// Daemon check interval in seconds
        #[arg(
            long = "interval",
            value_name = "SECONDS",
            default_value = "300",
            help = "Daemon check interval in seconds"
        )]
        interval: u64,

        /// The provider to use when several are in use (feature 071)
        #[arg(
            long = "provider",
            value_name = "NAME",
            help = "Provider to use when several are in use (putio, real-debrid)"
        )]
        provider: Option<String>,
    },

    /// Delete files from Put.io (deprecated: use 'files delete')
    #[command(about = "Delete files from Put.io", hide = true)]
    Delete {
        /// Specific file IDs to delete
        #[arg(value_name = "FILES", help = "Specific file IDs to delete")]
        files: Vec<putio_sync_client::RemoteId>,

        /// Delete all files
        #[arg(
            short = 'a',
            long = "all",
            help = "Delete all files (requires confirmation)",
            conflicts_with = "files"
        )]
        all: bool,

        /// Filter files by name pattern
        #[arg(
            short = 'f',
            long = "filter",
            value_name = "PATTERN",
            help = "Filter files by name pattern, as in folder rules (e.g., \"*.txt\")"
        )]
        filter: Option<String>,

        /// Delete folders recursively
        #[arg(
            short = 'r',
            long = "recursive",
            help = "Delete folders and their contents recursively"
        )]
        recursive: bool,

        /// Delete files before date
        #[arg(
            long = "before",
            value_name = "DATE",
            help = "Delete files created before date (e.g., \"2026-01\")"
        )]
        before: Option<String>,

        /// Dry run (show what would be deleted)
        #[arg(
            long = "dry-run",
            help = "Show what would be deleted without actually deleting"
        )]
        dry_run: bool,

        /// Skip confirmation prompt
        #[arg(
            short = 'y',
            long = "yes",
            help = "Skip confirmation prompt",
            conflicts_with = "dry_run"
        )]
        yes: bool,

        /// The provider to use when several are in use (feature 071)
        #[arg(
            long = "provider",
            value_name = "NAME",
            help = "Provider to use when several are in use (putio, real-debrid)"
        )]
        provider: Option<String>,
    },

    /// Display download statistics
    Stat {
        /// Show breakdown by file extension
        #[arg(long = "by-extension", help = "Show breakdown by file extension")]
        by_extension: bool,

        /// Show stats since date
        #[arg(
            long = "since",
            value_name = "DATE",
            help = "Show stats since date (e.g., \"2025-01-01\")"
        )]
        since: Option<String>,

        /// Show stats until date
        #[arg(
            long = "until",
            value_name = "DATE",
            help = "Show stats until date (that day included)"
        )]
        until: Option<String>,

        /// Output format
        #[arg(
            short = 'o',
            long = "output",
            value_name = "FORMAT",
            default_value = "table",
            value_parser = ["table", "json"],
            hide_possible_values = true,
            help = "Output format (table, json)"
        )]
        output: String,
    },

    /// Find releases through your own Prowlarr or Jackett (feature 068)
    #[command(
        about = "Search for releases through your own Prowlarr or Jackett",
        long_about = "Search the Torznab feed set under [search] in the config file and list \
                      the results: size, seeders, age and indexer. Nothing is added: use \
                      Release search in the web UI to add a result, where the release check \
                      runs first."
    )]
    Search {
        /// The words to search for
        #[arg(value_name = "QUERY", required = true, help = "Words to search for")]
        query: Vec<String>,

        /// Most results to list
        #[arg(
            short = 'n',
            long = "limit",
            value_name = "N",
            help = "Most results to list (1 to 100; the config's limit when left out)"
        )]
        limit: Option<usize>,

        /// Print the results as JSON
        #[arg(long = "json", help = "Print JSON instead of a table")]
        json: bool,
    },

    /// View download and delete history
    History {
        /// Filter by action
        #[arg(
            long = "action",
            value_name = "ACTION",
            help = "Filter by action (downloaded, deleted)"
        )]
        action: Option<String>,

        /// Show history since date
        #[arg(
            long = "since",
            value_name = "DATE",
            help = "Show history since date (e.g., \"2025-01-01\")"
        )]
        since: Option<String>,

        /// Show history until date
        #[arg(
            long = "until",
            value_name = "DATE",
            help = "Show history until date (that day included)"
        )]
        until: Option<String>,

        /// Limit number of results
        #[arg(
            short = 'n',
            long = "limit",
            value_name = "N",
            default_value = "50",
            help = "Limit number of results"
        )]
        limit: usize,

        /// Offset for pagination
        #[arg(
            long = "offset",
            value_name = "N",
            default_value = "0",
            help = "Offset for pagination"
        )]
        offset: usize,

        /// Output format
        #[arg(
            short = 'o',
            long = "output",
            value_name = "FORMAT",
            default_value = "table",
            value_parser = ["table", "json", "csv"],
            hide_possible_values = true,
            help = "Output format (table, json, csv)"
        )]
        output: String,
    },

    /// Add torrents to Put.io (deprecated: use 'transfers add')
    #[command(about = "Add torrents to Put.io", hide = true)]
    Create {
        /// Torrent files or magnet links to add
        #[arg(
            value_name = "SOURCES",
            help = "Torrent files (.torrent), magnet files (.magnet) or magnet links to add"
        )]
        sources: Vec<String>,

        /// Watch directories for .torrent files
        #[arg(
            short = 'w',
            long = "watch",
            value_name = "PATHS",
            help = "Watch directories for .torrent and .magnet files",
            num_args = 1..
        )]
        watch: Vec<PathBuf>,

        /// Parent folder ID for downloads
        #[arg(
            long = "parent-id",
            value_name = "ID",
            help = "Parent folder ID for downloads [default: 0 (root)]"
        )]
        parent_id: Option<i64>,

        /// Run in daemon mode (continuous watching)
        #[arg(
            short = 'd',
            long = "daemon",
            help = "Run in daemon mode (continuous watching)"
        )]
        daemon: bool,

        /// Watch check interval in seconds
        #[arg(
            long = "interval",
            value_name = "SECONDS",
            default_value = "60",
            help = "Watch check interval in seconds"
        )]
        interval: u64,

        /// The provider to use when several are in use (feature 071)
        #[arg(
            long = "provider",
            value_name = "NAME",
            help = "Provider to use when several are in use (putio, real-debrid)"
        )]
        provider: Option<String>,
    },

    /// Manage download queue
    #[command(about = "Manage download queue", subcommand)]
    Queue(QueueCommands),

    /// Manage Put.io transfers
    #[command(about = "Manage Put.io transfers", subcommand)]
    Transfers(TransfersCommands),

    /// Run combined download sync and torrent watch daemon
    #[cfg(feature = "server")]
    #[command(
        about = "Run putio-sync: sync downloads, watch folders and serve the web UI",
        long_about = "Run putio-sync: sync downloads, watch folders and serve the web UI. \
                      This is what the Docker image runs."
    )]
    Daemon {
        /// Download sync interval in seconds
        #[arg(
            long = "download-interval",
            value_name = "SECONDS",
            help = "Download sync interval in seconds; pins it over sync.interval_secs (default 300)"
        )]
        download_interval: Option<u64>,

        /// Watch check interval in seconds
        #[arg(
            long = "watch-interval",
            value_name = "SECONDS",
            help = "Watch check interval in seconds; pins it over watch.refresh_cycle (default 60)"
        )]
        watch_interval: Option<u64>,

        /// Watch directories for .torrent files
        #[arg(
            short = 'w',
            long = "watch",
            value_name = "PATHS",
            help = "Watch directories for .torrent files (uses config if not specified)",
            num_args = 0..
        )]
        watch: Vec<PathBuf>,

        /// Filter files for download by name pattern
        #[arg(
            short = 'f',
            long = "filter",
            hide = true,
            value_name = "PATTERN",
            help = "Filter files for download by name pattern, as in folder rules (e.g., \"*.mkv\")"
        )]
        filter: Option<String>,

        /// What to do when a file already exists locally [default: config on_existing]
        #[arg(long = "on-existing", value_enum, conflicts_with = "skip_existing")]
        on_existing: Option<OnExisting>,

        /// Same as --on-existing resume
        #[arg(long = "skip-existing", help = "Same as --on-existing resume")]
        skip_existing: bool,

        /// Delete from Put.io after successful download
        #[arg(
            long = "delete-after",
            hide = true,
            help = "Delete from Put.io after successful download"
        )]
        delete_after: bool,

        /// Delete empty folders after downloading files from them
        #[arg(
            long = "delete-empty-folders",
            hide = true,
            help = "Delete empty folders after downloading all files from them (default: true)"
        )]
        delete_empty_folders: Option<bool>,

        /// Parent folder ID for torrent uploads
        #[arg(
            long = "parent-id",
            value_name = "ID",
            help = "Parent folder ID for torrent uploads [default: 0 (root)]"
        )]
        parent_id: Option<i64>,

        /// Disable download sync (watch only)
        #[arg(
            long = "watch-only",
            hide = true,
            help = "Only watch for torrents, disable download sync"
        )]
        watch_only: bool,

        /// Disable torrent watching (download only)
        #[arg(
            long = "download-only",
            hide = true,
            help = "Only sync downloads, disable torrent watching",
            conflicts_with = "watch_only"
        )]
        download_only: bool,
        /// Archive directory for processed torrents
        #[arg(
            long = "archive-dir",
            hide = true,
            value_name = "PATH",
            help = "Move torrent files to this directory after upload (cannot use with --delete-torrents)",
            conflicts_with = "delete_torrents"
        )]
        archive_dir: Option<PathBuf>,
        /// Delete torrent files after upload
        #[arg(
            long = "delete-torrents",
            hide = true,
            help = "Delete torrent files after successful upload (cannot use with --archive-dir)",
            conflicts_with = "archive_dir"
        )]
        delete_torrents: bool,
    },

    /// Start HTTP API server with optional daemon modes
    #[cfg(feature = "server")]
    #[command(about = "Start only the HTTP API (advanced); most people want 'daemon'")]
    Server {
        /// Enable watch mode for monitoring torrent directories
        #[arg(
            short = 'w',
            long = "watch",
            help = "Enable watch mode for torrent files"
        )]
        watch: bool,

        /// Enable download mode for automatic downloading
        #[arg(
            short = 'd',
            long = "download",
            help = "Enable automatic download mode"
        )]
        download: bool,

        /// Port for every API address; without it, the configured ports
        #[arg(
            short = 'p',
            long = "port",
            value_name = "PORT",
            help = "Port for every API address (default: the [api] bind ports)"
        )]
        port: Option<u16>,

        /// One address instead of `[api] bind`: an IP, an interface name or `tailnet`,
        /// with or without `:port`
        #[arg(
            short = 'b',
            long = "bind",
            value_name = "ADDRESS",
            help = "Listen on this address only: IP, interface or tailnet, optionally :port (default: [api] bind)"
        )]
        bind: Option<String>,
    },

    /// Show system status and health information
    #[command(about = "Show system status and health information")]
    Status {
        /// Show detailed diagnostics
        #[arg(
            short = 'd',
            long = "detailed",
            help = "Show detailed diagnostics report"
        )]
        detailed: bool,

        /// Output in JSON format
        #[arg(short = 'j', long = "json", help = "Output in JSON format")]
        json: bool,
    },

    /// Quick health check (exit code 0 = healthy, 1 = issues)
    #[command(about = "Quick health check - exits with status code")]
    Health {},

    /// Comprehensive debug information dump
    #[command(about = "Show comprehensive debug information for troubleshooting")]
    Debug {},

    /// Check Put.io, the sync state, this machine and the connection (feature 010)
    #[command(
        about = "Run health checks and offer safe fixes",
        long_about = "Run every health check and print OK, warning or problem for each, \
                      with what to do about it. Exit code: 0 ok, 1 warning, 2 problem, \
                      3 the doctor could not run.\n\n\
                      With --fix ID, preview that fix and apply it. Fixes that delete \
                      ask first unless --yes."
    )]
    Doctor {
        /// Print the report as JSON
        #[arg(long = "json", help = "Print JSON instead of text")]
        json: bool,

        /// List what Put.io, the download folder and Radarr/Sonarr disagree on
        #[arg(
            long = "library",
            conflicts_with = "fix",
            help = "List the Library check's findings instead of the health report"
        )]
        library: bool,

        /// Fix to preview and apply, e.g. dead_queue_rows.remove
        #[arg(
            long = "fix",
            value_name = "FIX_ID",
            help = "Preview and apply this fix"
        )]
        fix: Option<String>,

        /// Only preview the fix
        #[arg(
            long = "dry-run",
            requires = "fix",
            help = "Show what the fix would do without changing anything"
        )]
        dry_run: bool,

        /// Apply a deleting fix without asking
        #[arg(
            short = 'y',
            long = "yes",
            requires = "fix",
            conflicts_with = "dry_run",
            help = "Skip the confirmation prompt"
        )]
        yes: bool,
    },

    /// Long-term archive of metrics, database and usage summary (feature 041)
    #[cfg(feature = "server")]
    #[command(
        subcommand,
        about = "Save metrics, database copies and usage summaries",
        long_about = "Save the 5-minute resource series from Prometheus, a gzipped copy of \
                      the database, and daily and monthly usage CSVs, into one archive folder. \
                      Exit code: 0 done, 1 bad arguments or config, 2 Prometheus error, \
                      3 database error, 4 archive folder error."
    )]
    Archive(ArchiveCommands),

    /// Plugin tools for authors (feature 059)
    #[cfg(feature = "plugins")]
    #[command(subcommand, about = "Check a plugin folder")]
    Plugins(PluginsCommands),

    /// Crash reports kept next to the config file (feature 058)
    #[command(
        subcommand,
        name = "crash-report",
        about = "List, show and open crash reports",
        long_about = "Crash reports are written next to the config file when putio-sync \
                      panics, and when it stopped without a chance to write one. Nothing is \
                      sent anywhere: `open` prints a prefilled GitHub issue link (and opens it \
                      in your browser) for you to review and submit."
    )]
    CrashReport(CrashReportCommands),

    /// Anonymous usage stats, off by default (feature 058)
    #[command(
        subcommand,
        name = "usage-stats",
        about = "Show, enable or disable anonymous usage stats",
        long_about = "Anonymous usage stats are off by default. `show` prints the exact JSON \
                      that would be sent (a random install id, version, install kind, OS, \
                      which features are on and size buckets; never names, paths, hosts or \
                      Put.io data). Nothing is sent unless they are enabled and \
                      [usage_stats] endpoint names a receiver."
    )]
    UsageStats(UsageStatsCommands),

    /// The download folder guard (feature 073)
    #[command(
        subcommand,
        about = "Confirm the download folder",
        long_about = "Downloads are held while the download folder has no .putio-sync-folder \
                      file, so an empty folder left by a share that is not mounted is never \
                      filled. `confirm` writes that file into the folder; it never creates \
                      the folder."
    )]
    Folder(FolderCommands),

    /// First-run setup in the terminal (feature 013)
    #[cfg(feature = "server")]
    #[command(
        about = "Set up putio-sync: Put.io, download folder, what to download",
        long_about = "Ask for what the web setup wizard asks for, run a dry run, and write \
                      the config file once. The Put.io token comes from \
                      PUTIO_SYNC_PUTIO_TOKEN, the Put.io device link, or standard input; \
                      never a flag. Without a terminal, or with --yes, every suggestion is \
                      taken.\n\nExit code: 0 written, 1 error, 2 cancelled."
    )]
    Setup {
        /// Download folder
        #[arg(long = "download-dir", value_name = "PATH", help = "Download folder")]
        download_dir: Option<PathBuf>,

        /// Preset for the whole account
        #[arg(
            long = "preset",
            value_name = "NAME",
            help = "What to download, e.g. video"
        )]
        preset: Option<String>,

        /// Folder watched for .torrent and .magnet files
        #[arg(
            long = "watch-dir",
            value_name = "PATH",
            help = "Watch folder for .torrent and .magnet files"
        )]
        watch_dir: Option<PathBuf>,

        /// Turn Prometheus metrics on
        #[arg(
            long = "metrics",
            conflicts_with = "no_metrics",
            help = "Turn Prometheus metrics on"
        )]
        metrics: bool,

        /// Turn Prometheus metrics off
        #[arg(long = "no-metrics", help = "Turn Prometheus metrics off")]
        no_metrics: bool,

        /// Skip the dry run
        #[arg(long = "no-dry-run", help = "Skip the dry run")]
        no_dry_run: bool,

        /// Take every suggestion without asking
        #[arg(
            short = 'y',
            long = "yes",
            help = "Take every suggestion and write without asking"
        )]
        yes: bool,
    },
}

/// Options every archive command takes (feature 041)
#[cfg(feature = "server")]
#[derive(clap::Args, Debug)]
pub struct ArchiveCommon {
    /// Archive folder
    #[arg(
        long = "dir",
        value_name = "PATH",
        env = "PUTIO_SYNC_ARCHIVE_DIR",
        help = "Archive folder [default: <config dir>/archive]"
    )]
    pub dir: Option<PathBuf>,

    /// Stop when the archive folder has no manifest.jsonl
    #[arg(
        long = "require-manifest",
        help = "Fail if manifest.jsonl is missing (guards an unmounted share)"
    )]
    pub require_manifest: bool,
}

#[cfg(feature = "server")]
impl From<ArchiveCommon> for crate::commands::archive::ArchiveCommon {
    fn from(common: ArchiveCommon) -> Self {
        Self {
            dir: common.dir,
            require_manifest: common.require_manifest,
        }
    }
}

/// Where the archive commands read the 5-minute series
#[cfg(feature = "server")]
#[derive(clap::Args, Debug)]
pub struct ArchivePrometheus {
    /// Prometheus base URL
    #[arg(
        long = "prometheus",
        value_name = "URL",
        env = "PUTIO_SYNC_ARCHIVE_PROMETHEUS_URL",
        help = "Prometheus base URL, e.g. http://192.168.1.60:9090"
    )]
    pub prometheus: Option<String>,

    /// The `instance` label of this putio-sync
    #[arg(
        long = "instance",
        value_name = "VALUE",
        env = "PUTIO_SYNC_ARCHIVE_INSTANCE",
        help = "Prometheus instance label [default: the only putio-sync instance]"
    )]
    pub instance: Option<String>,
}

/// Download folder subcommands (feature 073)
#[derive(Subcommand, Debug)]
pub enum FolderCommands {
    /// Mark a folder as the download folder
    #[command(about = "Mark the download folder as the real one")]
    Confirm {
        /// The folder; the configured download folder when left out
        path: Option<PathBuf>,
    },
}

/// Crash report subcommands (feature 058)
#[derive(Subcommand, Debug)]
pub enum CrashReportCommands {
    /// List the reports, newest first
    #[command(about = "List crash reports")]
    List {
        /// Print JSON instead of a table
        #[arg(long = "json")]
        json: bool,
    },
    /// Print one report in full
    #[command(about = "Print a crash report in full, to check it before reporting")]
    Show {
        /// The report's id, from `crash-report list`
        #[arg(value_name = "ID")]
        id: String,
    },
    /// Print the GitHub issue link for a report and open it in the browser
    #[command(about = "Open a prefilled GitHub issue for a crash report")]
    Open {
        /// The report's id, from `crash-report list`
        #[arg(value_name = "ID")]
        id: String,
        /// Only print the links
        #[arg(long = "no-browser")]
        no_browser: bool,
    },
}

/// Usage stats subcommands (feature 058)
#[derive(Subcommand, Debug)]
pub enum UsageStatsCommands {
    /// Print the payload that would be sent
    #[command(about = "Print the exact JSON that would be sent")]
    Show,
    /// Turn the once-a-day send on
    #[command(about = "Turn anonymous usage stats on")]
    Enable,
    /// Turn it off
    #[command(about = "Turn anonymous usage stats off")]
    Disable,
}

/// Plugin subcommands (feature 059)
#[cfg(feature = "plugins")]
#[derive(Subcommand, Debug)]
pub enum PluginsCommands {
    /// Check a plugin folder the way Reload plugins does
    #[command(
        about = "Check a plugin folder's plugin.toml and entry file",
        long_about = "Check a plugin folder the way Reload plugins does: the manifest's fields, \
                      the entry file, and the Lua script's syntax (the script is compiled, not \
                      run). Needs no config or Put.io token.\n\nExit code: 0 no problems, \
                      1 problems, 2 not a folder."
    )]
    Check {
        /// The plugin's folder
        #[arg(value_name = "FOLDER")]
        folder: std::path::PathBuf,

        /// Print `{"name", "version", "problems"}` as JSON
        #[arg(long = "json")]
        json: bool,
    },
}

/// Archive subcommands (feature 041)
#[cfg(feature = "server")]
#[derive(Subcommand, Debug)]
pub enum ArchiveCommands {
    /// Save the 5-minute resource series of each finished day
    #[command(about = "Save each finished day of 5-minute metrics from Prometheus")]
    Metrics {
        #[command(flatten)]
        common: ArchiveCommon,

        #[command(flatten)]
        prometheus: ArchivePrometheus,

        /// Delete saved files older than this many days
        #[arg(
            long = "keep-days",
            value_name = "N",
            env = "PUTIO_SYNC_ARCHIVE_KEEP_DAYS",
            help = "Delete saved files older than N days [default: keep forever]"
        )]
        keep_days: Option<u32>,

        /// First day to save
        #[arg(
            long = "since",
            value_name = "YYYY-MM-DD",
            help = "First day to save [default: 366 days ago]"
        )]
        since: Option<chrono::NaiveDate>,
    },

    /// Save a compact copy of the database
    #[command(about = "Save a gzipped copy of the database (once per day)")]
    Db {
        #[command(flatten)]
        common: ArchiveCommon,

        /// Delete saved files older than this many days
        #[arg(
            long = "keep-days",
            value_name = "N",
            env = "PUTIO_SYNC_ARCHIVE_KEEP_DAYS",
            help = "Delete saved files older than N days [default: keep forever]"
        )]
        keep_days: Option<u32>,
    },

    /// Write daily and monthly usage CSVs
    #[command(about = "Write daily and monthly usage CSVs from history and metrics")]
    Summary {
        #[command(flatten)]
        common: ArchiveCommon,

        #[command(flatten)]
        prometheus: ArchivePrometheus,

        /// First day
        #[arg(
            long = "from",
            value_name = "YYYY-MM-DD",
            help = "First day [default: first day in the download history]"
        )]
        from: Option<chrono::NaiveDate>,

        /// Last day
        #[arg(
            long = "to",
            value_name = "YYYY-MM-DD",
            help = "Last day [default: today, UTC]"
        )]
        to: Option<chrono::NaiveDate>,
    },
}

/// File management subcommands
#[derive(Subcommand, Debug)]
pub enum FilesCommands {
    /// List files and folders from Put.io
    #[command(about = "List files and folders from Put.io")]
    List {
        /// Remote folder path or ID to list
        #[arg(value_name = "PATH", help = "Remote folder path or ID [default: root]")]
        path: Option<String>,

        /// List folder by ID instead of path
        #[arg(
            short = 'i',
            long = "id",
            value_name = "ID",
            help = "List folder by ID instead of path",
            conflicts_with = "path"
        )]
        id: Option<putio_sync_client::RemoteId>,

        /// List files recursively
        #[arg(short = 'r', long = "recursive", help = "List files recursively")]
        recursive: bool,

        /// Long format with details
        #[arg(
            short = 'l',
            long = "long",
            help = "Long format with details (size, date, etc.)"
        )]
        long: bool,

        /// Filter files by name pattern
        #[arg(
            short = 'f',
            long = "filter",
            value_name = "PATTERN",
            help = "Filter files by name pattern, as in folder rules (e.g., \"*.mkv,*.mp4 -*sample*\")"
        )]
        filter: Option<String>,

        /// Filter by file type
        #[arg(
            short = 't',
            long = "type",
            value_name = "TYPE",
            help = "Filter by type (file, folder, video, audio, image, archive)"
        )]
        file_type: Option<String>,

        /// Minimum file size filter
        #[arg(
            long = "min-size",
            value_name = "SIZE",
            help = "Filter by minimum file size (e.g., 100MB, 1GB)"
        )]
        min_size: Option<String>,

        /// Maximum file size filter
        #[arg(
            long = "max-size",
            value_name = "SIZE",
            help = "Filter by maximum file size (e.g., 100MB, 1GB)"
        )]
        max_size: Option<String>,

        /// Sort by field
        #[arg(
            long = "sort",
            value_name = "FIELD",
            help = "Sort by field (name, size, date)"
        )]
        sort: Option<String>,

        /// Reverse sort order
        #[arg(long = "reverse", help = "Reverse sort order")]
        reverse: bool,

        /// Output format
        #[arg(
            short = 'o',
            long = "output",
            value_name = "FORMAT",
            default_value = "table",
            help = "Output format (table, json, csv, tree)"
        )]
        output: String,

        /// Output filename
        #[arg(
            long = "output-file",
            value_name = "FILE",
            help = "Output filename (to be used with -o). Optional"
        )]
        output_file: Option<PathBuf>,

        /// The provider to use when several are in use (feature 071)
        #[arg(
            long = "provider",
            value_name = "NAME",
            help = "Provider to use when several are in use (putio, real-debrid)"
        )]
        provider: Option<String>,
    },

    /// Delete files from Put.io
    #[command(about = "Delete files from Put.io")]
    Delete {
        /// Specific file IDs to delete
        #[arg(value_name = "FILES", help = "Specific file IDs to delete")]
        files: Vec<putio_sync_client::RemoteId>,

        /// Delete all files
        #[arg(
            short = 'a',
            long = "all",
            help = "Delete all files (requires confirmation)",
            conflicts_with = "files"
        )]
        all: bool,

        /// Filter files by name pattern
        #[arg(
            short = 'f',
            long = "filter",
            value_name = "PATTERN",
            help = "Filter files by name pattern, as in folder rules (e.g., \"*.txt\")"
        )]
        filter: Option<String>,

        /// Delete folders recursively
        #[arg(
            short = 'r',
            long = "recursive",
            help = "Delete folders and their contents recursively"
        )]
        recursive: bool,

        /// Delete files before date
        #[arg(
            long = "before",
            value_name = "DATE",
            help = "Delete files created before date (e.g., \"2026-01\")"
        )]
        before: Option<String>,

        /// Dry run (show what would be deleted)
        #[arg(
            long = "dry-run",
            help = "Show what would be deleted without actually deleting"
        )]
        dry_run: bool,

        /// Skip confirmation prompt
        #[arg(
            short = 'y',
            long = "yes",
            help = "Skip confirmation prompt",
            conflicts_with = "dry_run"
        )]
        yes: bool,

        /// The provider to use when several are in use (feature 071)
        #[arg(
            long = "provider",
            value_name = "NAME",
            help = "Provider to use when several are in use (putio, real-debrid)"
        )]
        provider: Option<String>,
    },

    /// Remove empty folders from Put.io
    #[command(
        name = "clean-empty",
        about = "Remove empty folders from Put.io",
        long_about = "Remove empty folders from Put.io. A folder holding only empty folders \
                      counts as empty. The root, the watch upload folder, the sync folder, \
                      shared folders, save folders of unfinished transfers and folders \
                      younger than [cleanup] min_age_hours are kept."
    )]
    CleanEmpty {
        /// Dry run (show what would be removed)
        #[arg(
            long = "dry-run",
            help = "Show what would be removed without deleting anything"
        )]
        dry_run: bool,

        /// Skip confirmation prompt
        #[arg(
            short = 'y',
            long = "yes",
            help = "Skip confirmation prompt",
            conflicts_with = "dry_run"
        )]
        yes: bool,

        /// The provider to use when several are in use (feature 071)
        #[arg(
            long = "provider",
            value_name = "NAME",
            help = "Provider to use when several are in use (putio, real-debrid)"
        )]
        provider: Option<String>,
    },

    /// Free Put.io space by deleting the oldest files already downloaded
    #[command(
        name = "free-space",
        about = "Free Put.io space by deleting the oldest files already downloaded",
        long_about = "Delete the oldest Put.io files that are already downloaded, until \
                      [storage] target_free_percent of the account is free. Only files with \
                      a completed download whose local copy exists with the same size are \
                      deleted; queued and shared files and unfinished transfers are kept. \
                      Shows the list and asks before deleting."
    )]
    FreeSpace {
        /// Dry run (show what would be deleted)
        #[arg(
            long = "dry-run",
            help = "Show what would be deleted without deleting anything"
        )]
        dry_run: bool,

        /// Skip confirmation prompt
        #[arg(
            short = 'y',
            long = "yes",
            help = "Skip confirmation prompt",
            conflicts_with = "dry_run"
        )]
        yes: bool,

        /// The provider to use when several are in use (feature 071)
        #[arg(
            long = "provider",
            value_name = "NAME",
            help = "Provider to use when several are in use (putio, real-debrid)"
        )]
        provider: Option<String>,
    },
}

/// Queue management subcommands
#[derive(Subcommand, Debug)]
pub enum QueueCommands {
    /// List queue items
    #[command(about = "List queue items")]
    List {
        /// Filter by status
        #[arg(
            long = "status",
            value_name = "STATUS",
            help = "Filter by status (pending, downloading, paused, completed, failed)"
        )]
        status: Option<String>,

        /// Output format
        #[arg(
            short = 'o',
            long = "output",
            value_name = "FORMAT",
            default_value = "table",
            value_parser = ["table", "json"],
            hide_possible_values = true,
            help = "Output format (table, json)"
        )]
        output: String,
    },

    /// Add items to queue
    #[command(about = "Add files to download queue")]
    Add {
        /// File IDs to add to queue
        #[arg(value_name = "FILES", help = "File IDs to add to queue")]
        files: Vec<putio_sync_client::RemoteId>,

        /// Priority (higher = downloaded first)
        #[arg(
            short = 'p',
            long = "priority",
            value_name = "N",
            default_value = "0",
            help = "Priority (higher = downloaded first)"
        )]
        priority: i64,

        /// Add all files matching filter
        #[arg(
            short = 'a',
            long = "all",
            help = "Add all files matching filter",
            conflicts_with = "files"
        )]
        all: bool,

        /// Filter files by name pattern
        #[arg(
            short = 'f',
            long = "filter",
            value_name = "PATTERN",
            help = "Filter files by name pattern, as in folder rules (e.g., \"*.mkv\")"
        )]
        filter: Option<String>,

        /// The provider to use when several are in use (feature 071)
        #[arg(
            long = "provider",
            value_name = "NAME",
            help = "Provider to use when several are in use (putio, real-debrid)"
        )]
        provider: Option<String>,
    },

    /// Pause queue items
    #[command(about = "Pause queue items")]
    Pause {
        /// File IDs to pause
        #[arg(
            value_name = "FILES",
            help = "File IDs to pause (omit to turn on Pause local downloads)"
        )]
        files: Vec<putio_sync_client::RemoteId>,
    },

    /// Resume queue items
    #[command(about = "Resume queue items")]
    Resume {
        /// File IDs to resume
        #[arg(
            value_name = "FILES",
            help = "File IDs to resume (omit to turn off Pause local downloads)"
        )]
        files: Vec<putio_sync_client::RemoteId>,
    },

    /// Queue failed items again
    #[command(about = "Queue failed items again")]
    Retry {
        /// File IDs to retry
        #[arg(
            value_name = "FILES",
            help = "File IDs to retry (omit to retry every failed item)"
        )]
        files: Vec<putio_sync_client::RemoteId>,
    },

    /// Remove items from queue
    #[command(about = "Remove items from queue")]
    Remove {
        /// File IDs to remove
        #[arg(value_name = "FILES", help = "File IDs to remove")]
        files: Vec<putio_sync_client::RemoteId>,
    },

    /// Clear completed items
    #[command(about = "Clear completed items from queue")]
    Clear {
        /// Skip confirmation prompt
        #[arg(short = 'y', long = "yes", help = "Skip confirmation prompt")]
        yes: bool,
    },

    /// Update item priority
    #[command(about = "Update queue item priority")]
    Priority {
        /// File ID to update
        #[arg(value_name = "FILE", help = "File ID to update")]
        file_id: putio_sync_client::RemoteId,

        /// New priority
        #[arg(
            value_name = "PRIORITY",
            help = "New priority (higher = downloaded first)"
        )]
        priority: i64,
    },

    /// Show queue statistics
    #[command(about = "Show queue statistics")]
    Stats {
        /// Output format
        #[arg(
            short = 'o',
            long = "output",
            value_name = "FORMAT",
            default_value = "table",
            value_parser = ["table", "json"],
            hide_possible_values = true,
            help = "Output format (table, json)"
        )]
        output: String,
    },
}

/// Transfer management subcommands
#[derive(Subcommand, Debug)]
pub enum TransfersCommands {
    /// List active transfers
    #[command(about = "List active transfers")]
    List {
        /// Output format
        #[arg(
            short = 'o',
            long = "output",
            value_name = "FORMAT",
            default_value = "table",
            value_parser = ["table", "json"],
            hide_possible_values = true,
            help = "Output format (table, json)"
        )]
        output: String,

        /// The provider to use when several are in use (feature 071)
        #[arg(
            long = "provider",
            value_name = "NAME",
            help = "Provider to use when several are in use (putio, real-debrid)"
        )]
        provider: Option<String>,
    },

    /// Add torrents to Put.io
    #[command(about = "Add torrents to Put.io")]
    Add {
        /// Torrent files or magnet links to add
        #[arg(
            value_name = "SOURCES",
            help = "Torrent files (.torrent), magnet files (.magnet) or magnet links to add"
        )]
        sources: Vec<String>,

        /// Watch directories for .torrent files
        #[arg(
            short = 'w',
            long = "watch",
            value_name = "PATHS",
            help = "Watch directories for .torrent and .magnet files",
            num_args = 1..
        )]
        watch: Vec<PathBuf>,

        /// Parent folder ID for downloads
        #[arg(
            long = "parent-id",
            value_name = "ID",
            help = "Parent folder ID for downloads [default: 0 (root)]"
        )]
        parent_id: Option<i64>,

        /// Run in daemon mode (continuous watching)
        #[arg(
            short = 'd',
            long = "daemon",
            help = "Run in daemon mode (continuous watching)"
        )]
        daemon: bool,

        /// Watch check interval in seconds
        #[arg(
            long = "interval",
            value_name = "SECONDS",
            default_value = "60",
            help = "Watch check interval in seconds [default: 60]"
        )]
        interval: u64,

        /// The provider to use when several are in use (feature 071)
        #[arg(
            long = "provider",
            value_name = "NAME",
            help = "Provider to use when several are in use (putio, real-debrid)"
        )]
        provider: Option<String>,
    },

    /// Cancel transfers
    #[command(about = "Cancel one or more transfers")]
    Cancel {
        /// Transfer IDs to cancel
        #[arg(value_name = "IDS", help = "Transfer IDs to cancel")]
        transfer_ids: Vec<putio_sync_client::RemoteId>,

        /// Skip confirmation prompt
        #[arg(short = 'y', long = "yes", help = "Skip confirmation prompt")]
        yes: bool,

        /// The provider to use when several are in use (feature 071)
        #[arg(
            long = "provider",
            value_name = "NAME",
            help = "Provider to use when several are in use (putio, real-debrid)"
        )]
        provider: Option<String>,
    },

    /// Retry a failed transfer
    #[command(about = "Retry a failed transfer")]
    Retry {
        /// Transfer ID to retry
        #[arg(value_name = "ID", help = "Transfer ID to retry")]
        transfer_id: putio_sync_client::RemoteId,

        /// The provider to use when several are in use (feature 071)
        #[arg(
            long = "provider",
            value_name = "NAME",
            help = "Provider to use when several are in use (putio, real-debrid)"
        )]
        provider: Option<String>,
    },
}

impl Cli {
    /// Parse command-line arguments
    ///
    /// Help and the common argument errors are in the run's language; call
    /// `crate::i18n::init()` first.
    pub fn parse_args() -> Self {
        use clap::{CommandFactory, FromArgMatches};
        let matches = crate::i18n::localize(Self::command())
            .try_get_matches()
            .unwrap_or_else(|err| crate::i18n::exit_with(err));
        Self::from_arg_matches(&matches).unwrap_or_else(|err| err.exit())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use putio_sync_core::config::ExistingFile;

    #[test]
    fn test_cli_parse_no_args() {
        // This test just ensures the CLI structure is valid
        // Actual parsing would fail without a subcommand
    }

    #[test]
    fn test_default_output_format() {
        // Verify default output format for list command
        let cli = Cli::try_parse_from(["putio-sync", "list"]).unwrap();
        if let Commands::List { output, .. } = cli.command {
            assert_eq!(output, "table");
        } else {
            panic!("Expected List command");
        }
    }

    #[test]
    #[cfg(feature = "server")]
    fn test_archive_flags() {
        let cli = Cli::try_parse_from([
            "putio-sync",
            "archive",
            "metrics",
            "--prometheus",
            "http://p:9090",
            "--since",
            "2026-01-02",
            "--keep-days",
            "400",
            "--require-manifest",
        ])
        .unwrap();
        match cli.command {
            Commands::Archive(ArchiveCommands::Metrics {
                common,
                prometheus,
                keep_days,
                since,
            }) => {
                assert!(common.require_manifest);
                assert_eq!(common.dir, None);
                assert_eq!(prometheus.prometheus.as_deref(), Some("http://p:9090"));
                assert_eq!(keep_days, Some(400));
                assert_eq!(since, "2026-01-02".parse().ok());
            }
            _ => panic!("Expected archive metrics"),
        }
        // db takes neither --prometheus nor --since
        assert!(Cli::try_parse_from(["putio-sync", "archive", "db", "--prometheus", "x"]).is_err());
        assert!(Cli::try_parse_from(["putio-sync", "archive", "summary", "--to", "soon"]).is_err());
        assert!(
            Cli::try_parse_from(["putio-sync", "archive", "summary", "--to", "2026-11-02"]).is_ok()
        );
    }

    #[test]
    fn test_search_flags() {
        let cli =
            Cli::try_parse_from(["putio-sync", "search", "ubuntu", "24.04", "--json"]).unwrap();
        match cli.command {
            Commands::Search { query, limit, json } => {
                assert_eq!(query, ["ubuntu", "24.04"]);
                assert_eq!(limit, None);
                assert!(json);
            }
            _ => panic!("Expected search"),
        }
        assert!(Cli::try_parse_from(["putio-sync", "search"]).is_err());
        assert!(Cli::try_parse_from(["putio-sync", "search", "x", "-n", "5"]).is_ok());
        // Adding is the web UI's, where the release check runs first
        assert!(Cli::try_parse_from(["putio-sync", "search", "x", "--add", "1"]).is_err());
    }

    #[test]
    fn test_doctor_flags() {
        let cli = Cli::try_parse_from(["putio-sync", "doctor", "--json"]).unwrap();
        assert!(matches!(
            cli.command,
            Commands::Doctor {
                json: true,
                library: false,
                fix: None,
                dry_run: false,
                yes: false
            }
        ));
        let cli = Cli::try_parse_from(["putio-sync", "doctor", "--library"]).unwrap();
        assert!(matches!(
            cli.command,
            Commands::Doctor { library: true, .. }
        ));
        assert!(Cli::try_parse_from(["putio-sync", "doctor", "--library", "--fix", "x"]).is_err());
        let cli = Cli::try_parse_from([
            "putio-sync",
            "doctor",
            "--fix",
            "dead_queue_rows.remove",
            "--yes",
        ])
        .unwrap();
        match cli.command {
            Commands::Doctor { fix, yes, .. } => {
                assert_eq!(fix.as_deref(), Some("dead_queue_rows.remove"));
                assert!(yes);
            }
            _ => panic!("Expected doctor"),
        }
        assert!(Cli::try_parse_from(["putio-sync", "doctor", "--dry-run"]).is_err());
        let cli = Cli::try_parse_from(["putio-sync", "folder", "confirm", "/mnt/media"]).unwrap();
        match cli.command {
            Commands::Folder(FolderCommands::Confirm { path }) => {
                assert_eq!(path, Some(PathBuf::from("/mnt/media")));
            }
            _ => panic!("Expected folder confirm"),
        }
        let cli = Cli::try_parse_from(["putio-sync", "folder", "confirm"]).unwrap();
        assert!(matches!(
            cli.command,
            Commands::Folder(FolderCommands::Confirm { path: None })
        ));
        assert!(
            Cli::try_parse_from(["putio-sync", "doctor", "--fix", "x", "--dry-run", "-y"]).is_err()
        );
    }

    #[test]
    fn test_files_clean_empty_flags() {
        let cli = Cli::try_parse_from(["putio-sync", "files", "clean-empty", "--dry-run"]).unwrap();
        match cli.command {
            Commands::Files(FilesCommands::CleanEmpty { dry_run, yes, .. }) => {
                assert!(dry_run);
                assert!(!yes);
            }
            _ => panic!("Expected files clean-empty"),
        }
        assert!(Cli::try_parse_from(["putio-sync", "files", "clean-empty", "-y"]).is_ok());
        assert!(
            Cli::try_parse_from(["putio-sync", "files", "clean-empty", "--dry-run", "--yes"])
                .is_err()
        );
    }

    #[test]
    fn test_files_free_space_flags() {
        let cli = Cli::try_parse_from(["putio-sync", "files", "free-space", "--dry-run"]).unwrap();
        match cli.command {
            Commands::Files(FilesCommands::FreeSpace {
                dry_run,
                yes,
                provider,
            }) => {
                assert!(dry_run);
                assert!(!yes);
                assert_eq!(provider, None);
            }
            _ => panic!("Expected files free-space"),
        }
        assert!(Cli::try_parse_from(["putio-sync", "files", "free-space", "-y"]).is_ok());
        assert!(
            Cli::try_parse_from(["putio-sync", "files", "free-space", "--dry-run", "-y"]).is_err()
        );
    }

    #[test]
    fn test_on_existing_flag() {
        let cli =
            Cli::try_parse_from(["putio-sync", "download", "1", "--on-existing", "keep-both"])
                .unwrap();
        match cli.command {
            Commands::Download { on_existing, .. } => {
                assert_eq!(
                    on_existing.map(ExistingFile::from),
                    Some(ExistingFile::KeepBoth)
                )
            }
            _ => panic!("expected download"),
        }
        #[cfg(feature = "server")]
        assert!(
            Cli::try_parse_from(["putio-sync", "daemon", "--on-existing", "overwrite"]).is_ok()
        );
        assert!(
            Cli::try_parse_from(["putio-sync", "download", "1", "--on-existing", "rename"])
                .is_err()
        );
        let commands: &[&[&str]] = &[
            &["download", "1"],
            #[cfg(feature = "server")]
            &["daemon"],
        ];
        for &command in commands {
            let args = ["putio-sync"].iter().chain(command).chain(&[
                "--on-existing",
                "resume",
                "--skip-existing",
            ]);
            assert!(Cli::try_parse_from(args).is_err(), "{command:?}");
        }
    }

    #[test]
    fn test_verbose_flag() {
        let cli = Cli::try_parse_from(["putio-sync", "-vvv", "list"]).unwrap();
        assert_eq!(cli.verbose, 3);
    }

    #[test]
    fn test_quiet_flag() {
        let cli = Cli::try_parse_from(["putio-sync", "--quiet", "list"]).unwrap();
        assert!(cli.quiet);
    }

    #[test]
    fn test_config_flag() {
        let cli = Cli::try_parse_from(["putio-sync", "-c", "/tmp/config.toml", "list"]).unwrap();
        assert_eq!(cli.config, Some(PathBuf::from("/tmp/config.toml")));
    }

    #[test]
    fn test_list_with_filters() {
        let cli = Cli::try_parse_from([
            "putio-sync",
            "list",
            "--filter",
            "*.mp4",
            "--type",
            "video",
            "--long",
        ])
        .unwrap();

        if let Commands::List {
            filter,
            file_type,
            long,
            ..
        } = cli.command
        {
            assert_eq!(filter, Some("*.mp4".to_string()));
            assert_eq!(file_type, Some("video".to_string()));
            assert!(long);
        } else {
            panic!("Expected List command");
        }
    }
}
