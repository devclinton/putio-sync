//! `[provider]` and `[providers.<name>]`: the cloud providers this install uses
//! (features 069 and 071)
//!
//! `[provider] name` is the default provider, signed in from `[auth]`. It defaults to
//! `putio`, so a config written before this key existed means what it always did. The
//! names come from [`putio_sync_client::PROVIDERS`]; any other name is a config error.
//!
//! `[providers.<name>]` adds one more provider beside the default, with its own token.
//! With none of these sections there is one provider, made exactly as before; with one
//! or more, the providers answer as a set ([`putio_sync_client::Providers`]).
//!
//! Providers are made once at start, so a change to either section needs a restart
//! ([`crate::restart::RESTART_ONLY`]), except a provider's token ([`SIGNIN_KEYS`]),
//! which the daemon takes while it runs.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use putio_sync_client::realdebrid::device::{Signin, SigninSaved};
use putio_sync_client::{
    provider_info, registry, Capabilities, Credentials, Feature, Provider, ProviderInfo, Providers,
    PutioApiClient, DEFAULT_PROVIDER,
};
use serde::{Deserialize, Serialize};

use crate::config::{AuthMethod, Config};
use crate::error::{CoreError, CoreResult};

/// `[provider]`
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(default)]
pub struct CloudProviderConfig {
    /// The provider to use: `putio` (the default) or `real-debrid`.
    pub name: String,
}

impl Default for CloudProviderConfig {
    fn default() -> Self {
        Self {
            name: DEFAULT_PROVIDER.to_string(),
        }
    }
}

impl CloudProviderConfig {
    /// Nothing changed from the default (the section is left out when saving)
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The provider `name` stands for, or a config error that lists the known names
    pub fn info(&self) -> CoreResult<&'static ProviderInfo> {
        provider_info(&self.name)
            .ok_or_else(|| CoreError::ConfigError(registry::unknown_provider_message(&self.name)))
    }

    /// Check that `name` is a provider this version has
    pub fn validate(&self) -> CoreResult<()> {
        self.info().map(|_| ())
    }

    /// What the chosen provider can do; nothing when the name is unknown
    pub fn capabilities(&self) -> Capabilities {
        self.info()
            .map(|info| info.capabilities)
            .unwrap_or_default()
    }

    /// `Ok` when the chosen provider has `feature`; else an error that says it is not
    /// available with this provider. For a command to ask before it does anything.
    pub fn require(&self, feature: Feature) -> CoreResult<()> {
        let info = self.info()?;
        info.capabilities
            .require(info.name, feature)
            .map_err(|e| CoreError::ConfigError(e.to_string()))
    }
}

/// `[providers.<name>]`: one more provider to use beside the default one (feature 071)
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(default)]
pub struct ProviderSection {
    /// Whether this provider is used. `false` keeps the token and leaves the provider
    /// out.
    pub enabled: bool,
    /// The provider's API token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// Written by Real-Debrid's device sign-in: the client id made for this install.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// Written by the device sign-in: the client's secret.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    /// Written by the device sign-in: what a new token is asked for with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// Written by the device sign-in: when the token runs out, in seconds since 1970.
    /// The token is renewed before then and the new one saved here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_expires_at: Option<i64>,
    /// Real-Debrid: what to do with the torrents the account holds that putio-sync did
    /// not add, `ignore` or `download`. Unset: `ignore` beside another provider,
    /// `download` when Real-Debrid is the only one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub existing: Option<putio_sync_client::Existing>,
}

impl Default for ProviderSection {
    fn default() -> Self {
        Self {
            enabled: true,
            token: None,
            client_id: None,
            client_secret: None,
            refresh_token: None,
            token_expires_at: None,
            existing: None,
        }
    }
}

/// The keys of `[providers.<name>]` a sign-in writes. The daemon takes a new token
/// while it runs, so a change to these alone needs no restart.
pub const SIGNIN_KEYS: &[&str] = &[
    "token",
    "client_id",
    "client_secret",
    "refresh_token",
    "token_expires_at",
];

impl ProviderSection {
    /// Keep a device sign-in's renewal details (not its token: that goes to `[auth]`
    /// for the default provider and to `token` for one beside it)
    pub fn set_signin(&mut self, signin: &Signin) {
        self.client_id = Some(signin.client_id.clone());
        self.client_secret = Some(signin.client_secret.clone());
        self.refresh_token = Some(signin.refresh_token.clone());
        self.token_expires_at = Some(signin.expires_at);
    }

    /// The device sign-in this section holds, with `token` as its access token
    fn signin(&self, token: &str) -> Option<Signin> {
        let set = |v: &Option<String>| {
            v.as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
        };
        Some(Signin {
            token: token.trim().to_string(),
            client_id: set(&self.client_id)?,
            client_secret: set(&self.client_secret)?,
            refresh_token: set(&self.refresh_token)?,
            expires_at: self.token_expires_at.unwrap_or(0),
        })
    }
}

/// The token is never printed
impl std::fmt::Debug for ProviderSection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let token = if self.token.is_some() {
            "<set>"
        } else {
            "<unset>"
        };
        f.debug_struct("ProviderSection")
            .field("enabled", &self.enabled)
            .field("token", &format_args!("{token}"))
            .field("device_sign_in", &self.refresh_token.is_some())
            .field("existing", &self.existing)
            .finish()
    }
}

/// The token of a `[providers.<name>]` section, when it has one that is not blank
fn section_token(section: &ProviderSection) -> Option<&str> {
    section
        .token
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// Check `[providers.*]`: every name is a provider this version has, a section that is
/// on has a token, and the default provider is not given a second, different token
pub fn validate_sections(config: &Config) -> CoreResult<()> {
    for (name, section) in &config.providers {
        let info = provider_info(name).ok_or_else(|| {
            CoreError::ConfigError(format!(
                "unknown provider \"{name}\" in [providers.{name}]; this version supports: {}",
                putio_sync_client::provider_names().join(", ")
            ))
        })?;
        if name == &config.provider.name {
            let auth = config.auth.as_ref().and_then(|a| a.token.as_deref());
            if section_token(section).is_some_and(|t| Some(t) != auth.map(str::trim)) {
                return Err(CoreError::ConfigError(format!(
                    "[providers.{name}] has a token, but {} is the default provider and signs in \
                     from [auth]; remove the token from [providers.{name}]",
                    info.label
                )));
            }
        } else if section.enabled && section_token(section).is_none() {
            return Err(CoreError::ConfigError(format!(
                "[providers.{name}] has no token; set token, or enabled = false to leave {} out",
                info.label
            )));
        }
    }
    // A provider named for a watch folder or a category must be one in use
    let used = |name: &str| {
        name == config.provider.name || config.providers.get(name).is_some_and(|s| s.enabled)
    };
    let named = config
        .watch
        .provider
        .iter()
        .map(|name| ("[watch] provider".to_string(), name))
        .chain(config.arr.categories.iter().filter_map(|(category, c)| {
            Some((
                format!("[arr.categories.{category}] provider"),
                c.provider.as_ref()?,
            ))
        }));
    for (key, name) in named {
        if !used(name) {
            return Err(CoreError::ConfigError(format!(
                "{key} is \"{name}\", which is not a provider in use; add [providers.{name}] \
                 or name the default provider, {}",
                config.provider.name
            )));
        }
    }
    Ok(())
}

/// The providers this config uses, default first: `[provider] name`, then every
/// `[providers.<name>]` that is on. An unknown name is a config error.
pub fn in_use(config: &Config) -> CoreResult<Vec<&'static ProviderInfo>> {
    let default = config.provider.info()?;
    validate_sections(config)?;
    let mut all = vec![default];
    for (name, section) in &config.providers {
        if section.enabled && name != default.name {
            // validate_sections has checked the name
            all.extend(provider_info(name));
        }
    }
    Ok(all)
}

/// What the providers in use can do between them: a job that needs a feature runs when
/// any of them has it. Nothing when the config names an unknown provider.
pub fn capabilities_in_use(config: &Config) -> Capabilities {
    in_use(config)
        .unwrap_or_default()
        .into_iter()
        .fold(Capabilities::default(), |all, info| {
            all.or(info.capabilities)
        })
}

/// The sign-in details in `[auth]`, for [`connect`]
pub fn credentials(config: &Config) -> CoreResult<Credentials> {
    let missing = |what: &str| CoreError::ConfigError(what.to_string());
    let auth = config
        .auth
        .as_ref()
        .ok_or_else(|| missing("No authentication configured"))?;
    match auth.auth_method {
        AuthMethod::Token => Ok(Credentials::Token(
            auth.token
                .clone()
                .ok_or_else(|| missing("Token not configured"))?,
        )),
        AuthMethod::AppPassword => Ok(Credentials::AppPassword {
            username: auth
                .username
                .clone()
                .ok_or_else(|| missing("Username not configured"))?,
            password: auth
                .password
                .clone()
                .ok_or_else(|| missing("Password not configured"))?,
        }),
    }
}

/// What the provider `name` does with torrents putio-sync did not add: the config's
/// `[providers.<name>] existing`, else `ignore` when another provider is in use beside it
/// and `download` when it is the only one (071, FR-018)
pub fn existing(config: &Config, name: &str, alone: bool) -> putio_sync_client::Existing {
    use putio_sync_client::Existing;
    config
        .providers
        .get(name)
        .and_then(|section| section.existing)
        .unwrap_or(if alone {
            Existing::Download
        } else {
            Existing::Ignore
        })
}

/// What saves a renewed sign-in of the provider `name` to the config file at `path`
fn saver(path: PathBuf, name: &'static str) -> SigninSaved {
    Arc::new(
        move |signin: &Signin| match Config::save_provider_signin(&path, name, signin) {
            Ok(()) => tracing::debug!(provider = name, "Renewed token saved"),
            Err(e) => tracing::warn!(
                provider = name,
                "Renewed token not saved, so the next start signs in with the old one: {e}"
            ),
        },
    )
}

/// What [`connect_all`] made
pub struct Connected {
    /// The provider to use: the one the config chooses, or the set of several
    pub provider: Arc<dyn Provider>,
    /// The Put.io client among them, for what only Put.io has
    pub putio: Option<Arc<PutioApiClient>>,
}

/// Make the provider the config chooses, signed in from `[auth]`; with
/// `[providers.<name>]` sections, the set of all of them
///
/// An unknown `[provider] name` is refused here even where [`Config::validate`] only
/// warns: there is nothing to run without a provider.
pub fn connect(config: &Config) -> CoreResult<Arc<dyn Provider>> {
    connect_all(config).map(|connected| connected.provider)
}

/// [`connect`], and the Put.io client by itself when Put.io is one of the providers
pub fn connect_all(config: &Config) -> CoreResult<Connected> {
    connect_all_saving(config, None)
}

/// [`connect_all`] for a program that keeps running or may renew a token: a renewed
/// device sign-in is saved to the config file at `path`
pub fn connect_all_saving(config: &Config, path: Option<&Path>) -> CoreResult<Connected> {
    let client = |e: putio_sync_client::ClientError| CoreError::ConfigError(e.to_string());
    let mut putio = None;
    let mut members: Vec<Arc<dyn Provider>> = Vec::new();
    let used = in_use(config)?;
    let alone = used.len() == 1;
    for (i, info) in used.into_iter().enumerate() {
        let credentials = if i == 0 {
            credentials(config)?
        } else {
            let token = config.providers.get(info.name).and_then(section_token);
            // in_use has checked that the section is there and has a token
            Credentials::Token(token.unwrap_or_default().to_string())
        };
        // A device sign-in kept in the provider's section renews that token
        let signin = match &credentials {
            Credentials::Token(token) => config
                .providers
                .get(info.name)
                .and_then(|section| section.signin(token)),
            _ => None,
        };
        let credentials = match signin {
            Some(signin) => Credentials::Device {
                signin,
                saved: path.map(|path| saver(path.to_path_buf(), info.name)),
            },
            None => credentials,
        };
        if info.name == DEFAULT_PROVIDER {
            let made = Arc::new(registry::connect_putio(credentials).map_err(client)?);
            putio = Some(made.clone());
            members.push(made);
        } else {
            let options = registry::Options {
                existing: existing(config, info.name, alone),
            };
            if info.name == putio_sync_client::realdebrid::NAME && path.is_some() {
                let written = config
                    .providers
                    .get(info.name)
                    .and_then(|section| section.existing)
                    .is_some();
                tracing::info!(
                    provider = info.name,
                    existing = options.existing.as_str(),
                    "Torrents putio-sync did not add: {} ({})",
                    match options.existing {
                        putio_sync_client::Existing::Ignore => "left alone",
                        putio_sync_client::Existing::Download => "downloaded",
                    },
                    match (written, alone) {
                        (true, _) => "set in the config",
                        (false, true) => "the default for the only provider",
                        (false, false) => "the default beside another provider",
                    }
                );
            }
            members.push(registry::connect_with(info.name, credentials, options).map_err(client)?);
        }
    }
    let default = members.remove(0);
    let provider = if members.is_empty() {
        default
    } else {
        Arc::new(Providers::new(default, members).map_err(client)?)
    };
    Ok(Connected { provider, putio })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_config_without_the_key_uses_putio_and_saves_without_it() {
        let config: Config = toml::from_str("[download]\nworkers = 2\n").unwrap();
        assert_eq!(config.provider.name, "putio");
        assert!(config.provider.validate().is_ok());
        assert_eq!(config.provider.capabilities(), Capabilities::PUTIO);
        let saved = toml::to_string(&config).unwrap();
        assert!(!saved.contains("[provider]"), "{saved}");
    }

    fn device_signin(token: &str) -> Signin {
        Signin {
            token: token.to_string(),
            client_id: "id".to_string(),
            client_secret: "secret".to_string(),
            refresh_token: "refresh".to_string(),
            expires_at: 99,
        }
    }

    #[test]
    fn a_device_sign_in_is_saved_where_its_provider_signs_in_from() {
        let dir = tempfile::tempdir().unwrap();
        // Beside Put.io: the token is the section's
        let beside = dir.path().join("beside.toml");
        std::fs::write(
            &beside,
            "# mine\n[auth]\ntoken = \"putio-token\"\n\n[providers.real-debrid]\ntoken = \"old\"\n",
        )
        .unwrap();
        Config::save_provider_signin(&beside, "real-debrid", &device_signin("new")).unwrap();
        let text = std::fs::read_to_string(&beside).unwrap();
        assert!(text.starts_with("# mine\n"), "{text}");
        let config: Config = toml::from_str(&text).unwrap();
        assert_eq!(
            config.auth.as_ref().unwrap().token.as_deref(),
            Some("putio-token")
        );
        let section = &config.providers["real-debrid"];
        assert_eq!(section.token.as_deref(), Some("new"));
        assert_eq!(section.refresh_token.as_deref(), Some("refresh"));
        assert_eq!(section.token_expires_at, Some(99));
        assert!(validate_sections(&config).is_ok());
        assert!(!format!("{section:?}").contains("secret"));

        // As the default provider: the token is `[auth]`'s, the rest the section's
        let default = dir.path().join("default.toml");
        std::fs::write(
            &default,
            "[provider]\nname = \"real-debrid\"\n[auth]\ntoken = \"old\"\n",
        )
        .unwrap();
        Config::save_provider_signin(&default, "real-debrid", &device_signin("new")).unwrap();
        let config = Config::load(&default).unwrap();
        assert_eq!(config.auth.as_ref().unwrap().token.as_deref(), Some("new"));
        let section = &config.providers["real-debrid"];
        assert_eq!(section.token, None);
        assert_eq!(section.client_id.as_deref(), Some("id"));
        assert!(validate_sections(&config).is_ok());
        assert_eq!(in_use(&config).unwrap().len(), 1);
        // Made with the renewal details, as one provider
        let connected = connect_all_saving(&config, Some(&default)).unwrap();
        assert_eq!(connected.provider.name(), "real-debrid");
        assert!(connected.provider.members().is_none());
    }

    #[test]
    fn putio_by_name_is_the_same_as_no_key() {
        let config: Config = toml::from_str("[provider]\nname = \"putio\"\n").unwrap();
        assert!(config.provider.is_default());
        assert!(config.provider.validate().is_ok());
        for feature in Feature::ALL {
            assert!(config.provider.require(feature).is_ok());
        }
    }

    #[test]
    fn a_name_this_version_lacks_is_a_config_error_that_lists_the_known_ones() {
        for name in ["alldebrid", "fake", "PutIO", ""] {
            let config: Config =
                toml::from_str(&format!("[provider]\nname = \"{name}\"\n")).unwrap();
            let error = config.validate().unwrap_err().to_string();
            assert!(error.contains("unknown provider"), "{error}");
            assert!(error.contains(&format!("\"{name}\"")), "{error}");
            assert!(error.contains("supports: putio, real-debrid"), "{error}");
            assert_eq!(config.provider.capabilities(), Capabilities::default());
            assert!(config.provider.require(Feature::Folders).is_err());
            // And it is kept when saved, so the mistake stays visible
            assert!(toml::to_string(&config).unwrap().contains("[provider]"));
        }
    }

    #[test]
    fn connect_signs_in_from_auth_and_refuses_an_unknown_name() {
        let mut config: Config =
            toml::from_str("[auth]\nauth_method = \"Token\"\ntoken = \"t\"\n").unwrap();
        let provider = connect(&config).unwrap();
        assert_eq!(provider.name(), "putio");
        assert!(provider.as_putio().is_some());

        config.provider.name = "alldebrid".to_string();
        let error = connect(&config).err().expect("unknown").to_string();
        assert!(error.contains("unknown provider \"alldebrid\""), "{error}");

        // Real-Debrid takes the same [auth] token and has none of the optional features
        config.provider.name = "real-debrid".to_string();
        assert!(config.provider.validate().is_ok());
        let provider = connect(&config).unwrap();
        assert_eq!(provider.name(), "real-debrid");
        assert!(provider.as_putio().is_none());
        assert!(config.provider.require(Feature::Folders).is_err());

        config.provider.name = "putio".to_string();
        config.auth = None;
        let error = connect(&config).err().expect("no auth").to_string();
        assert!(error.contains("No authentication configured"), "{error}");
    }

    const BOTH: &str = "[auth]\nauth_method = \"Token\"\ntoken = \"p\"\n\n\
                        [providers.real-debrid]\ntoken = \"rd-secret\"\n";

    #[test]
    fn without_a_providers_section_there_is_one_provider_and_no_set() {
        let config: Config =
            toml::from_str("[auth]\nauth_method = \"Token\"\ntoken = \"t\"\n").unwrap();
        assert!(config.providers.is_empty());
        assert!(!toml::to_string(&config).unwrap().contains("providers"));
        let names: Vec<_> = in_use(&config).unwrap().iter().map(|p| p.name).collect();
        assert_eq!(names, ["putio"]);
        let connected = connect_all(&config).unwrap();
        assert!(connected.provider.members().is_none(), "no set is made");
        assert_eq!(connected.provider.capabilities(), Capabilities::PUTIO);
        assert!(connected.putio.is_some());
        assert_eq!(capabilities_in_use(&config), Capabilities::PUTIO);
    }

    #[test]
    fn a_watch_folder_or_a_category_names_a_provider_in_use() {
        let base = "[auth]\nauth_method = \"Token\"\ntoken = \"t\"\n";
        let both = format!("{base}[providers.real-debrid]\ntoken = \"rd\"\n");
        let config: Config = toml::from_str(&format!(
            "{both}[watch]\nprovider = \"real-debrid\"\n[arr.categories.tv]\nprovider = \"putio\"\n"
        ))
        .unwrap();
        config.validate().unwrap();
        assert_eq!(config.watch.provider.as_deref(), Some("real-debrid"));
        assert_eq!(
            config.arr.categories["tv"].provider.as_deref(),
            Some("putio")
        );

        // Named, but not in use
        for text in [
            format!("{base}[watch]\nprovider = \"real-debrid\"\n"),
            format!("{base}[arr.categories.tv]\nprovider = \"real-debrid\"\n"),
            format!("{both}[watch]\nprovider = \"nope\"\n"),
        ] {
            let config: Config = toml::from_str(&text).unwrap();
            let error = config.validate().unwrap_err().to_string();
            assert!(error.contains("not a provider in use"), "{error}");
        }

        // Neither key is saved while unset
        let config: Config = toml::from_str(base).unwrap();
        let saved = toml::to_string(&config).unwrap();
        assert!(!saved.contains("provider"), "{saved}");
    }

    #[test]
    fn existing_torrents_are_ignored_beside_another_provider_and_downloaded_alone() {
        use putio_sync_client::Existing;
        let config: Config = toml::from_str(BOTH).unwrap();
        assert_eq!(existing(&config, "real-debrid", false), Existing::Ignore);
        let config: Config = toml::from_str(&format!("{BOTH}existing = \"download\"\n")).unwrap();
        config.validate().unwrap();
        assert_eq!(existing(&config, "real-debrid", false), Existing::Download);
        assert!(toml::to_string(&config)
            .unwrap()
            .contains("existing = \"download\""));

        let alone: Config = toml::from_str(
            "[provider]\nname = \"real-debrid\"\n[auth]\nauth_method = \"Token\"\ntoken = \"r\"\n",
        )
        .unwrap();
        assert_eq!(existing(&alone, "real-debrid", true), Existing::Download);
        assert!(toml::from_str::<Config>(&format!("{BOTH}existing = \"some\"\n")).is_err());
    }

    #[test]
    fn a_providers_section_adds_a_provider_beside_the_default() {
        let config: Config = toml::from_str(BOTH).unwrap();
        config.validate().unwrap();
        let connected = connect_all(&config).unwrap();
        let names: Vec<_> = putio_sync_client::each(&*connected.provider)
            .iter()
            .map(|p| p.name())
            .collect();
        assert_eq!(names, ["putio", "real-debrid"]);
        assert!(connected.putio.is_some());
        assert!(connected.provider.as_putio().is_some());

        // Real-Debrid as the default, Put.io beside it
        let config: Config = toml::from_str(
            "[provider]\nname = \"real-debrid\"\n[auth]\nauth_method = \"Token\"\ntoken = \"r\"\n\
             [providers.putio]\ntoken = \"p\"\n",
        )
        .unwrap();
        let connected = connect_all(&config).unwrap();
        assert_eq!(connected.provider.name(), "real-debrid");
        assert!(connected.putio.is_some());
        assert_eq!(capabilities_in_use(&config), Capabilities::PUTIO);

        // Switched off: the token stays in the file and the provider is left out
        let config: Config = toml::from_str(&format!("{BOTH}enabled = false\n")).unwrap();
        config.validate().unwrap();
        assert!(connect(&config).unwrap().members().is_none());
        assert!(toml::to_string(&config).unwrap().contains("rd-secret"));
    }

    #[test]
    fn a_providers_section_that_cannot_work_is_a_config_error() {
        let error = |text: &str| {
            let config: Config = toml::from_str(text).unwrap();
            config.validate().unwrap_err().to_string()
        };
        let unknown = error("[providers.alldebrid]\ntoken = \"t\"\n");
        assert!(
            unknown.contains("unknown provider \"alldebrid\""),
            "{unknown}"
        );
        assert!(unknown.contains("[providers.alldebrid]"), "{unknown}");
        let no_token = error("[providers.real-debrid]\nenabled = true\n");
        assert!(no_token.contains("has no token"), "{no_token}");
        let twice = error(
            "[auth]\nauth_method = \"Token\"\ntoken = \"a\"\n[providers.putio]\ntoken = \"b\"\n",
        );
        assert!(twice.contains("signs in from [auth]"), "{twice}");
        // None of them repeats a token
        for message in [unknown, no_token, twice] {
            assert!(!message.contains("\"t\"") && !message.contains("\"b\""));
        }
    }

    #[test]
    fn a_providers_token_is_never_printed() {
        let config: Config = toml::from_str(BOTH).unwrap();
        let printed = format!("{config:?}");
        assert!(!printed.contains("rd-secret"), "{printed}");
        assert!(printed.contains("<set>"), "{printed}");
    }
}
