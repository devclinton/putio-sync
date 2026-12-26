//! Command implementations for putio-sync CLI

use putio_sync_core::t;

#[cfg(feature = "server")]
pub mod archive;
pub mod clean_empty;
pub mod crash_report;
pub mod create;
#[cfg(feature = "server")]
pub mod daemon;
pub mod delete;
pub mod doctor;
pub mod download;
pub mod folder;
pub mod free_space;
pub mod history;
pub mod languages;
pub mod list;
pub mod login;
#[cfg(feature = "plugins")]
pub mod plugins;
pub mod queue;
pub mod search;
#[cfg(feature = "server")]
pub mod server;
#[cfg(feature = "server")]
pub mod setup;
#[cfg(feature = "server")]
pub mod setup_mode;
pub mod stat;
pub mod status;
pub mod transfers;
pub mod usage_stats;

#[cfg(feature = "server")]
pub use archive::execute_archive;
pub use clean_empty::execute_clean_empty;
pub use create::execute_create;
#[cfg(feature = "server")]
pub use daemon::execute_daemon;
pub use delete::execute_delete;
pub use doctor::execute_doctor;
pub use download::execute_download;
pub use free_space::execute_free_space;
pub use history::execute_history;
pub use list::execute_list;
pub use login::execute_login;
pub use search::execute_search;
#[cfg(feature = "server")]
pub use server::execute_server;
#[cfg(feature = "server")]
pub use setup::execute_setup;
pub use stat::execute_stat;
pub use status::{execute_debug, execute_health, execute_status};

/// The config a running `daemon` holds for the API: `[api]` token resolved (the
/// environment override wins over the file) when the API listens, as `api_listener::start`
/// writes it into the state. The hub starts from this, so a hand edit of the file that
/// changes nothing compares equal to it.
#[cfg(feature = "server")]
pub(crate) fn daemon_runtime_config(
    mut config: putio_sync_core::config::Config,
) -> putio_sync_core::error::CoreResult<putio_sync_core::config::Config> {
    let api = config.resolve_api()?.value;
    if api.listen {
        config.api.auth_token = api.token;
    }
    Ok(config)
}

/// What a reload does to a config read from the file before it can be applied: the
/// startup validation, then what `daemon` does to the config it holds. A config that
/// fails is refused and the running one stays.
#[cfg(feature = "server")]
pub(crate) fn daemon_reload(
    config: putio_sync_core::config::Config,
) -> putio_sync_core::error::CoreResult<putio_sync_core::config::Config> {
    config.validate()?;
    daemon_runtime_config(config)
}

/// The same for `server`: the token applies in every case, the environment wins
#[cfg(feature = "server")]
pub(crate) fn server_reload(
    mut config: putio_sync_core::config::Config,
) -> putio_sync_core::error::CoreResult<putio_sync_core::config::Config> {
    config.validate()?;
    config.api.auth_token = config.resolve_api()?.value.token;
    Ok(config)
}

/// Stop a command the chosen provider cannot run (feature 069), before it signs in or
/// reads anything. A command asks for the features it needs; every command that calls
/// this is also still written against Put.io, so any other provider is refused too. An
/// unknown `[provider] name` is the config error it is everywhere else.
pub(crate) fn putio_only(
    provider: &putio_sync_core::provider::CloudProviderConfig,
    needs: &[putio_sync_client::Feature],
) -> anyhow::Result<()> {
    let info = provider.info()?;
    let has_all = needs.iter().all(|f| info.capabilities.has(*f));
    if has_all && info.name == putio_sync_client::DEFAULT_PROVIDER {
        return Ok(());
    }
    Err(anyhow::anyhow!(
        "{}",
        t!(
            "This command is not available with the provider in use ({0}).",
            info.label
        )
    ))
}

/// The provider a one-shot command works with (feature 071): the one `--provider` names,
/// else every provider in use (one, or the set of several, which lists them all and
/// sends what is done to an id to the provider that holds it). A provider without a
/// feature the command needs is refused before it signs in or reads anything (with no
/// `--provider`, the default is asked), as is a name that is unknown or not in use. A
/// renewed device sign-in is saved to the config at `path`. Real-Debrid is given the
/// database's record of the torrents putio-sync added (its `existing = "ignore"` shows
/// only those), so what a one-shot command adds or lists matches the daemon.
pub(crate) async fn provider_for(
    config: &putio_sync_core::config::Config,
    path: Option<&std::path::Path>,
    name: Option<&str>,
    needs: &[putio_sync_client::Feature],
) -> anyhow::Result<std::sync::Arc<dyn putio_sync_client::Provider>> {
    let provider = connect_for(config, path, name, needs)?;
    if keeps_a_ledger(&*provider) {
        let db_path = putio_sync_core::database::prepare(config, path).await;
        match putio_sync_db::Database::new(&db_path).await {
            Ok(db) => {
                provider.set_ledger(db.ledger());
            }
            // Real-Debrid with `existing = "ignore"` then shows none of its torrents
            // rather than every one
            Err(e) => tracing::warn!(
                "The database at {} could not be opened ({e}); Real-Debrid cannot tell which torrents putio-sync added",
                db_path.display()
            ),
        }
    }
    Ok(provider)
}

/// Whether `provider`, or a member of the set, is Real-Debrid (the one provider that
/// keeps a ledger)
fn keeps_a_ledger(provider: &dyn putio_sync_client::Provider) -> bool {
    match provider.members() {
        Some(members) => members.iter().any(|m| keeps_a_ledger(&**m)),
        None => provider.name() == putio_sync_client::realdebrid::NAME,
    }
}

/// [`provider_for`] without the ledger: for commands that open the database themselves
/// (`download`) or work with Put.io only
pub(crate) fn connect_for(
    config: &putio_sync_core::config::Config,
    path: Option<&std::path::Path>,
    name: Option<&str>,
    needs: &[putio_sync_client::Feature],
) -> anyhow::Result<std::sync::Arc<dyn putio_sync_client::Provider>> {
    let default = config.provider.info()?;
    let info = match name {
        Some(name) => putio_sync_client::provider_info(name).ok_or_else(|| {
            anyhow::anyhow!(
                "{}",
                putio_sync_client::registry::unknown_provider_message(name)
            )
        })?,
        None => default,
    };
    refuse_unless(info, needs.iter().all(|f| info.capabilities.has(*f)))?;
    check_signed_in(config, default)?;
    let connected = putio_sync_core::provider::connect_all_saving(config, path)?;
    match name {
        None => Ok(connected.provider),
        Some(_) => Ok(putio_sync_client::member(&connected.provider, name)?),
    }
}

/// The name of the provider that holds `id`, for a column or a JSON field; `None` with
/// one provider in use, so a one-provider install prints what it always printed
pub(crate) fn owner_name(
    provider: &dyn putio_sync_client::Provider,
    id: &putio_sync_client::RemoteId,
) -> Option<&'static str> {
    provider.members()?;
    putio_sync_client::provider::owner(provider, id)
        .ok()
        .map(|p| p.name())
}

/// The config file at `path`: the default config when no file is there (not set up
/// yet), an error naming the file when it exists but cannot be read or parsed. Running
/// on defaults instead points the command at another database and shows an empty queue
/// or history, with nothing to say why.
pub(crate) fn config_or_default(
    path: &std::path::Path,
) -> anyhow::Result<putio_sync_core::config::Config> {
    use putio_sync_core::config::Config;
    // Only a file known to be absent is "not set up yet". One that cannot be looked at
    // (a broken link, a folder without access) is reported like any other failure.
    if matches!(path.try_exists(), Ok(false)) && path.symlink_metadata().is_err() {
        return Ok(Config::default());
    }
    Config::load(path)
        .map_err(|e| anyhow::anyhow!("Could not load config file {}: {e}", path.display()))
}

/// The first second (`--since`) or the last second (`--until`) of the day `date` names,
/// in the form history timestamps are stored in, so that both bounds include their day.
/// History timestamps are UTC, and so are these days.
pub(crate) fn day_bound(date: Option<&str>, end_of_day: bool) -> anyhow::Result<Option<String>> {
    let Some(date) = date else {
        return Ok(None);
    };
    // 2025-01-15, 2025/01/15, 01/15/2025, 15-Jan-2025
    let day = ["%Y-%m-%d", "%Y/%m/%d", "%m/%d/%Y", "%d-%b-%Y"]
        .iter()
        .find_map(|format| chrono::NaiveDate::parse_from_str(date, format).ok());
    let Some(day) = day else {
        anyhow::bail!(
            "Invalid date format: '{}'. Expected format: YYYY-MM-DD",
            date
        );
    };
    let time = if end_of_day { "23:59:59" } else { "00:00:00" };
    Ok(Some(format!("{} {time}", day.format("%Y-%m-%d"))))
}

/// The config at `path` (the default path without one) and that path, for a command
/// that also saves a renewed sign-in to it. See [`config_or_default`].
pub(crate) fn config_and_path(
    path: Option<std::path::PathBuf>,
) -> anyhow::Result<(putio_sync_core::config::Config, std::path::PathBuf)> {
    use putio_sync_core::config::Config;
    let path = match path {
        Some(path) => path,
        None => Config::default_path()?,
    };
    let config = config_or_default(&path)?;
    Ok((config, path))
}

/// [`provider_for`] for a command still written against Put.io: the Put.io provider by
/// itself, when `--provider` names it or it is the default. Any other provider is
/// refused with the same "not available" message.
pub(crate) fn putio_for(
    config: &putio_sync_core::config::Config,
    path: Option<&std::path::Path>,
    name: Option<&str>,
    needs: &[putio_sync_client::Feature],
) -> anyhow::Result<PutioCommand> {
    let info = match name {
        Some(name) => putio_sync_client::provider_info(name),
        None => config.provider.info().ok(),
    };
    if let Some(info) = info {
        refuse_unless(info, info.name == putio_sync_client::DEFAULT_PROVIDER)?;
    }
    let name = name.or(Some(putio_sync_client::DEFAULT_PROVIDER));
    let provider = connect_for(config, path, name, needs)?;
    match provider.as_putio() {
        Some(_) => Ok(PutioCommand(provider)),
        None => Err(not_available(provider.name())),
    }
}

/// The Put.io provider [`putio_for`] chose; it derefs to the Put.io client
pub(crate) struct PutioCommand(std::sync::Arc<dyn putio_sync_client::Provider>);

impl PutioCommand {
    /// The provider itself, for what takes any provider
    pub(crate) fn provider(&self) -> std::sync::Arc<dyn putio_sync_client::Provider> {
        self.0.clone()
    }
}

impl std::ops::Deref for PutioCommand {
    type Target = putio_sync_client::PutioApiClient;

    fn deref(&self) -> &Self::Target {
        self.0
            .as_putio()
            .expect("putio_for checked that this is Put.io")
    }
}

fn refuse_unless(info: &putio_sync_client::ProviderInfo, ok: bool) -> anyhow::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(not_available(info.label))
    }
}

pub(crate) fn not_available(label: &str) -> anyhow::Error {
    anyhow::anyhow!(
        "{}",
        t!(
            "This command is not available with the provider in use ({0}).",
            label
        )
    )
}

/// The default provider's sign-in is in `[auth]`; say what to do when it is missing
fn check_signed_in(
    config: &putio_sync_core::config::Config,
    default: &putio_sync_client::ProviderInfo,
) -> anyhow::Result<()> {
    use putio_sync_core::config::AuthMethod;
    let auth = config.auth.as_ref().ok_or_else(|| {
        anyhow::anyhow!("No authentication configured. Run 'putio-sync login' first.")
    })?;
    if default.name != putio_sync_client::DEFAULT_PROVIDER {
        return match auth.token {
            Some(_) => Ok(()),
            None => Err(anyhow::anyhow!(
                "No {} token is configured. Run 'putio-sync login --provider {}'",
                default.label,
                default.name
            )),
        };
    }
    match auth.auth_method {
        AuthMethod::Token if auth.token.is_none() => Err(missing_token()),
        AuthMethod::AppPassword if auth.username.is_none() => Err(missing_username()),
        AuthMethod::AppPassword if auth.password.is_none() => Err(missing_password()),
        _ => Ok(()),
    }
}

/// The error for a missing OAuth token, with the next step (the same for every command)
pub(crate) fn missing_token() -> anyhow::Error {
    anyhow::anyhow!(
        "No Put.io token is configured. Run 'putio-sync login' to sign in, or run 'putio-sync setup' \
         (it reads PUTIO_SYNC_PUTIO_TOKEN), or set [auth] token in the config file"
    )
}

/// The error for a missing app-password username
pub(crate) fn missing_username() -> anyhow::Error {
    anyhow::anyhow!(
        "No Put.io username is configured for app-password sign-in. Set [auth] username in the \
         config file, or run 'putio-sync login' to use an OAuth token instead"
    )
}

/// The error for a missing app password
pub(crate) fn missing_password() -> anyhow::Error {
    anyhow::anyhow!(
        "No Put.io app password is configured. Set [auth] password in the config file, or run \
         'putio-sync login' to use an OAuth token instead"
    )
}

/// Check a `--filter` value like a saved folder-rule pattern (feature 020): text that
/// can't mean what was typed stops the command, and warnings go to stderr
pub(crate) fn check_filter(text: &str) -> anyhow::Result<()> {
    let warnings = putio_sync_core::pattern::check(text)
        .map_err(|e| anyhow::anyhow!("invalid --filter {text:?}: {e}"))?;
    for warning in warnings {
        eprintln!(
            "{}",
            t!("Warning: --filter {0}: {1}", format!("{:?}", text), warning)
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::config_and_path;

    #[test]
    fn a_config_file_that_does_not_parse_is_an_error_naming_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[download\nworkers = 2\n").unwrap();

        let error = config_and_path(Some(path.clone())).unwrap_err().to_string();

        assert!(error.contains(&path.display().to_string()), "{error}");
    }

    #[test]
    fn without_a_config_file_the_defaults_are_used() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");

        let (config, used) = config_and_path(Some(path.clone())).unwrap();

        assert_eq!(used, path);
        assert!(config.auth.is_none());
    }

    #[test]
    fn a_folder_in_place_of_the_config_file_is_an_error_naming_it() {
        let dir = tempfile::tempdir().unwrap();

        let error = config_and_path(Some(dir.path().to_path_buf()))
            .unwrap_err()
            .to_string();

        assert!(error.contains(&dir.path().display().to_string()), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_config_link_that_points_nowhere_is_an_error_naming_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::os::unix::fs::symlink(dir.path().join("gone.toml"), &path).unwrap();

        let error = config_and_path(Some(path.clone())).unwrap_err().to_string();

        assert!(error.contains(&path.display().to_string()), "{error}");
    }

    #[test]
    fn a_valid_config_file_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[download]\nworkers = 7\n").unwrap();

        let (config, _) = config_and_path(Some(path)).unwrap();

        assert_eq!(config.download.workers, 7);
    }
}
