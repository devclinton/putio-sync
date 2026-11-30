//! `[provider]`: which cloud provider this install uses (feature 069)
//!
//! One provider per install. `name` defaults to `putio`, so a config written before
//! this key existed means what it always did. The names come from
//! [`putio_sync_client::PROVIDERS`]; any other name is a config error. The provider is
//! made once at start, so a change to `name` needs a restart
//! ([`crate::restart::RESTART_ONLY`]).

use std::sync::Arc;

use putio_sync_client::{
    provider_info, registry, Capabilities, Credentials, Feature, Provider, ProviderInfo,
    DEFAULT_PROVIDER,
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

/// Make the provider the config chooses, signed in from `[auth]`
///
/// An unknown `[provider] name` is refused here even where [`Config::validate`] only
/// warns: there is nothing to run without a provider.
pub fn connect(config: &Config) -> CoreResult<Arc<dyn Provider>> {
    let info = config.provider.info()?;
    registry::connect(info.name, credentials(config)?)
        .map_err(|e| CoreError::ConfigError(e.to_string()))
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
}
