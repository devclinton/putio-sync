//! # putio-sync CLI
//!
//! Command-line interface for putio-sync

mod logging;

// Import from library
use putio_sync_cli::cli;
use putio_sync_cli::commands;

#[cfg(feature = "server")]
use cli::ArchiveCommands;
use cli::{Cli, Commands, QueueCommands, TransfersCommands};
use putio_sync_core::config::{Config, ExistingFile};
use std::io::Write;
use tracing::{debug, error, info};

// musl's malloc serialises on one lock, which hurts under the multi-threaded runtime
#[cfg(target_env = "musl")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// Get version string with git commit info
fn get_version_with_commit() -> String {
    let version = env!("CARGO_PKG_VERSION");

    // Try to get git commit hash at compile time
    match option_env!("GIT_HASH") {
        Some(hash) => format!("v{} ({})", version, hash),
        None => {
            // If GIT_HASH wasn't set, try to get it from git command at compile time
            match std::process::Command::new("git")
                .args(["rev-parse", "--short", "HEAD"])
                .output()
            {
                Ok(output) if output.status.success() => {
                    let hash_string = String::from_utf8_lossy(&output.stdout);
                    let hash = hash_string.trim();
                    if !hash.is_empty() {
                        format!("v{} ({})", version, hash)
                    } else {
                        format!("v{}", version)
                    }
                }
                _ => format!("v{}", version),
            }
        }
    }
}

/// Stack for the thread that runs the CLI. Parsing the arguments takes more than the 1 MB
/// Windows gives the main thread in debug builds, so match Linux's 8 MB.
const MAIN_STACK_SIZE: usize = 8 * 1024 * 1024;

fn main() {
    // The language first: help and argument errors are already translated (060)
    putio_sync_cli::i18n::init();
    let cli = std::thread::Builder::new()
        .name("main".to_string())
        .stack_size(MAIN_STACK_SIZE)
        .spawn(run)
        .expect("failed to start the main thread");
    // A panic has already been reported by the thread; exit as a panicking main would
    if cli.join().is_err() {
        std::process::exit(101);
    }
}

#[tokio::main]
async fn run() {
    // Get version with commit info
    let version = get_version_with_commit();

    let args = match std::panic::catch_unwind(Cli::parse_args) {
        Ok(args) => args,
        Err(_) => {
            eprintln!("Error: failed to parse command line arguments");
            std::process::exit(1);
        }
    };

    // Completions need no config, token or logging
    if let Commands::Completions { shell } = &args.command {
        use clap::CommandFactory;
        clap_complete::generate(
            *shell,
            &mut Cli::command(),
            "putio-sync",
            &mut std::io::stdout(),
        );
        let _ = std::io::stdout().flush();
        return;
    }

    // The language list needs no config, token or logging (feature 060)
    if let Commands::Languages { json } = &args.command {
        let _ = commands::languages::execute(*json, &mut std::io::stdout().lock());
        let _ = std::io::stdout().flush();
        return;
    }

    // Plugin checks need no config, token or logging (feature 059)
    #[cfg(feature = "plugins")]
    if let Commands::Plugins(cli::PluginsCommands::Check { folder, json }) = &args.command {
        let code = commands::plugins::execute_check(folder, *json, &mut std::io::stdout().lock());
        std::process::exit(code);
    }

    // Crash reports are files next to the config: no config load, token or logging (058)
    if let Commands::CrashReport(command) = &args.command {
        use commands::crash_report::CrashReportCommands as Run;
        let run = match command {
            cli::CrashReportCommands::List { json } => Run::List { json: *json },
            cli::CrashReportCommands::Show { id } => Run::Show { id: id.clone() },
            cli::CrashReportCommands::Open { id, no_browser } => Run::Open {
                id: id.clone(),
                no_browser: *no_browser,
            },
        };
        let code = commands::crash_report::execute(
            &run,
            args.config.as_deref(),
            &mut std::io::stdout().lock(),
        );
        std::process::exit(code);
    }

    // Usage stats show the payload and edit one setting: no token or logging (058)
    if let Commands::UsageStats(command) = &args.command {
        use commands::usage_stats::UsageStatsCommands as Run;
        let run = match command {
            cli::UsageStatsCommands::Show => Run::Show,
            cli::UsageStatsCommands::Enable => Run::Enable,
            cli::UsageStatsCommands::Disable => Run::Disable,
        };
        let code = commands::usage_stats::execute(
            run,
            args.config.as_deref(),
            &mut std::io::stdout().lock(),
        )
        .await;
        std::process::exit(code);
    }

    // Load config early for logging configuration; what happened is logged once logging is up
    let mut config_note = String::from("No config file given, using the built-in defaults");
    let mut config = if let Some(config_path) = args.config.as_ref() {
        match Config::load(config_path) {
            Ok(cfg) => {
                config_note = format!("Loaded config from {}", config_path.display());
                cfg
            }
            Err(e) => {
                eprintln!(
                    "Warning: failed to load config from {}: {:#}; using defaults",
                    config_path.display(),
                    e
                );
                Config::default()
            }
        }
    } else {
        Config::default()
    };

    // Override log level based on verbosity flags
    if args.quiet {
        config.logging.level = "error".to_string();
    } else {
        config.logging.level = match args.verbose {
            0 => "info".to_string(),
            1 => "debug".to_string(),
            _ => "trace".to_string(),
        };
    }

    // Secrets to mask in the lines kept for the web UI's Logs page (feature 047)
    putio_sync_core::log_redact::set_secrets(config.secret_values());

    // Initialize logging system. The doctor's stdout is its report (and search's its results),
    // so their logs go to stderr.
    #[cfg(feature = "server")]
    let report_on_stdout = matches!(
        args.command,
        Commands::Doctor { .. }
            | Commands::Setup { .. }
            | Commands::Archive(_)
            | Commands::Search { .. }
    );
    #[cfg(not(feature = "server"))]
    let report_on_stdout = matches!(
        args.command,
        Commands::Doctor { .. } | Commands::Search { .. }
    );
    // Only the long-running commands log to stdout, where a container's log collector
    // reads it. Every other command's stdout is its result, so its log goes to stderr
    // and `-o json` output can be piped without `--quiet`.
    #[cfg(feature = "server")]
    let long_running = matches!(
        args.command,
        Commands::Daemon { .. } | Commands::Server { .. }
    );
    #[cfg(not(feature = "server"))]
    let long_running = false;
    putio_sync_core::logging::console_to_stderr(!long_running);
    putio_sync_core::logging::color_for_run(args.color);
    if report_on_stdout {
        logging::init_stderr(&config.logging);
    } else if let Err(e) = putio_sync_core::logging::init_logging(&config.logging) {
        eprintln!("Warning: failed to initialize logging: {}", e);
        eprintln!("Warning: falling back to basic logging");
        logging::init(args.verbose, args.quiet, &config.logging);
    }

    // Log startup information
    info!("putio-sync {}", version);
    debug!("{}", config_note);
    debug!(
        "Built for {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );

    debug!("Verbosity level: {}", args.verbose);
    debug!("Quiet mode: {}", args.quiet);

    // Handle commands
    let result = match args.command {
        // Handled above, before config and logging
        Commands::Completions { .. } | Commands::Languages { .. } => Ok(()),
        Commands::Login {
            no_save,
            no_browser,
            provider,
            device,
        } => commands::execute_login(no_save, no_browser, provider, device, args.config).await,
        Commands::Files(files_cmd) => match files_cmd {
            cli::FilesCommands::List {
                path,
                id,
                recursive,
                long,
                filter,
                file_type,
                min_size,
                max_size,
                sort,
                reverse,
                output,
                output_file,
                provider,
            } => {
                commands::execute_list(
                    path,
                    id,
                    recursive,
                    long,
                    filter,
                    file_type,
                    min_size,
                    max_size,
                    sort,
                    reverse,
                    output,
                    output_file,
                    provider,
                    args.config,
                )
                .await
            }
            cli::FilesCommands::Delete {
                files,
                all,
                filter,
                recursive,
                before,
                dry_run,
                yes,
                provider,
            } => {
                commands::execute_delete(
                    files,
                    all,
                    filter,
                    recursive,
                    before,
                    dry_run,
                    yes,
                    provider,
                    args.config,
                )
                .await
            }
            cli::FilesCommands::CleanEmpty {
                dry_run,
                yes,
                provider,
            } => commands::execute_clean_empty(dry_run, yes, provider, args.config).await,
            cli::FilesCommands::FreeSpace {
                dry_run,
                yes,
                provider,
            } => commands::execute_free_space(dry_run, yes, provider, args.config).await,
        },
        Commands::List {
            path,
            id,
            recursive,
            long,
            filter,
            file_type,
            min_size,
            max_size,
            sort,
            reverse,
            output,
            output_file,
            provider,
        } => {
            commands::execute_list(
                path,
                id,
                recursive,
                long,
                filter,
                file_type,
                min_size,
                max_size,
                sort,
                reverse,
                output,
                output_file,
                provider,
                args.config,
            )
            .await
        }
        Commands::Download {
            files,
            all,
            filter,
            dir,
            workers,
            chunk_size,
            buffer_size,
            bandwidth_limit,
            no_resume,
            on_existing,
            skip_existing,
            delete_after,
            delete_empty_folders,
            sort,
            reverse,
            progress,
            daemon,
            interval,
            provider,
        } => {
            commands::execute_download(
                files,
                all,
                filter,
                dir,
                workers,
                chunk_size,
                buffer_size,
                bandwidth_limit,
                no_resume,
                on_existing
                    .map(Into::into)
                    .or(skip_existing.then_some(ExistingFile::Resume)),
                delete_after,
                delete_empty_folders,
                sort,
                reverse,
                progress,
                daemon,
                interval,
                provider,
                args.config,
            )
            .await
        }
        Commands::Delete {
            files,
            all,
            filter,
            recursive,
            before,
            dry_run,
            yes,
            provider,
        } => {
            commands::execute_delete(
                files,
                all,
                filter,
                recursive,
                before,
                dry_run,
                yes,
                provider,
                args.config,
            )
            .await
        }
        Commands::Stat {
            by_extension,
            since,
            until,
            output,
        } => commands::execute_stat(by_extension, since, until, output, args.config).await,
        Commands::Search { query, limit, json } => {
            commands::execute_search(query, limit, json, args.config).await
        }
        Commands::History {
            action,
            since,
            until,
            limit,
            offset,
            output,
        } => {
            commands::execute_history(action, since, until, limit, offset, output, args.config)
                .await
        }
        Commands::Create {
            sources,
            watch,
            parent_id,
            daemon,
            interval,
            provider,
        } => {
            commands::execute_create(
                sources,
                watch,
                parent_id,
                daemon,
                interval,
                provider,
                args.config,
            )
            .await
        }
        Commands::Queue(queue_cmd) => match queue_cmd {
            QueueCommands::List { status, output } => {
                commands::queue::execute_list(status, output, args.config).await
            }
            QueueCommands::Add {
                files,
                priority,
                all,
                filter,
                provider,
            } => {
                commands::queue::execute_add(files, priority, all, filter, provider, args.config)
                    .await
            }
            QueueCommands::Pause { files } => {
                commands::queue::execute_pause(files, args.config).await
            }
            QueueCommands::Resume { files } => {
                commands::queue::execute_resume(files, args.config).await
            }
            QueueCommands::Retry { files } => {
                commands::queue::execute_retry(files, args.config).await
            }
            QueueCommands::Remove { files } => {
                commands::queue::execute_remove(files, args.config).await
            }
            QueueCommands::Clear { yes } => commands::queue::execute_clear(yes, args.config).await,
            QueueCommands::Priority { file_id, priority } => {
                commands::queue::execute_priority(file_id, priority, args.config).await
            }
            QueueCommands::Stats { output } => {
                commands::queue::execute_stats(output, args.config).await
            }
        },
        Commands::Transfers(transfers_cmd) => match transfers_cmd {
            TransfersCommands::List { output, provider } => {
                commands::transfers::execute_list(output, provider, args.config).await
            }
            TransfersCommands::Add {
                sources,
                watch,
                parent_id,
                daemon,
                interval,
                provider,
            } => {
                commands::execute_create(
                    sources,
                    watch,
                    parent_id,
                    daemon,
                    interval,
                    provider,
                    args.config,
                )
                .await
            }
            TransfersCommands::Cancel {
                transfer_ids,
                yes,
                provider,
            } => {
                commands::transfers::execute_cancel(transfer_ids, yes, provider, args.config).await
            }
            TransfersCommands::Retry {
                transfer_id,
                provider,
            } => commands::transfers::execute_retry(transfer_id, provider, args.config).await,
        },
        #[cfg(feature = "server")]
        Commands::Daemon {
            download_interval,
            watch_interval,
            watch,
            filter,
            on_existing,
            skip_existing,
            delete_after,
            delete_empty_folders,
            parent_id,
            watch_only,
            download_only,
            archive_dir,
            delete_torrents,
        } => {
            // The effective settings are logged by execute_daemon once the config is loaded.
            debug!("Entering daemon mode");

            commands::execute_daemon(
                download_interval,
                watch_interval,
                watch,
                filter,
                on_existing
                    .map(Into::into)
                    .or(skip_existing.then_some(ExistingFile::Resume)),
                delete_after,
                delete_empty_folders,
                parent_id,
                watch_only,
                download_only,
                archive_dir,
                delete_torrents,
                args.config,
            )
            .await
        }
        #[cfg(feature = "server")]
        Commands::Server {
            watch,
            download,
            port,
            bind,
        } => commands::execute_server(watch, download, port, bind, args.config).await,
        Commands::Status { detailed, json } => {
            commands::execute_status(args.config, detailed, json).await
        }
        Commands::Health {} => commands::execute_health(args.config).await,
        Commands::Folder(cli::FolderCommands::Confirm { path }) => {
            commands::folder::execute_confirm(path, args.config).await
        }
        Commands::Debug {} => commands::execute_debug(args.config).await,
        #[cfg(feature = "server")]
        Commands::Setup {
            download_dir,
            preset,
            watch_dir,
            metrics,
            no_metrics,
            no_dry_run,
            yes,
        } => {
            let setup_args = commands::setup::SetupArgs {
                download_dir,
                preset,
                watch_dir,
                metrics: (metrics || no_metrics).then_some(metrics),
                no_dry_run,
                yes,
            };
            let code = commands::execute_setup(setup_args, args.config).await;
            let _ = std::io::stdout().flush();
            std::process::exit(code);
        }
        #[cfg(feature = "plugins")]
        Commands::Plugins(_) => unreachable!("handled before the config loads"),
        Commands::CrashReport(_) => unreachable!("handled before the config loads"),
        Commands::UsageStats(_) => unreachable!("handled before the config loads"),
        #[cfg(feature = "server")]
        Commands::Archive(job) => {
            let job = match job {
                ArchiveCommands::Metrics {
                    common,
                    prometheus,
                    keep_days,
                    since,
                } => commands::archive::ArchiveJob::Metrics {
                    common: common.into(),
                    prometheus: prometheus.prometheus,
                    instance: prometheus.instance,
                    keep_days,
                    since,
                },
                ArchiveCommands::Db { common, keep_days } => commands::archive::ArchiveJob::Db {
                    common: common.into(),
                    keep_days,
                },
                ArchiveCommands::Summary {
                    common,
                    prometheus,
                    from,
                    to,
                } => commands::archive::ArchiveJob::Summary {
                    common: common.into(),
                    prometheus: prometheus.prometheus,
                    instance: prometheus.instance,
                    from,
                    to,
                },
            };
            let code = commands::execute_archive(job, args.config).await;
            let _ = std::io::stdout().flush();
            std::process::exit(code);
        }
        Commands::Doctor {
            json,
            library,
            fix,
            dry_run,
            yes,
        } => {
            let code =
                commands::execute_doctor(json, library, fix, dry_run, yes, args.config).await;
            let _ = std::io::stdout().flush();
            std::process::exit(code);
        }
    };

    // Handle command execution errors
    if let Err(e) = result {
        // `{:#}` prints the whole cause chain, not just the outermost context
        // Only the prefix is translated; the chain is the same text the log has
        eprintln!("{}", putio_sync_core::t!("Error: {0}", format!("{e:#}")));
        error!("Error: {:#}", e);
        std::process::exit(1);
    }
}
