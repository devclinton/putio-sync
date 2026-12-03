//! The providers this build knows, and the one place a provider is made (feature 069)
//!
//! `[provider] name` in the config is looked up in [`PROVIDERS`]. A provider is added
//! in two steps, both in this file: a row in [`PROVIDERS`] and an arm in [`connect`].
//! Nothing else names a provider.

use std::sync::Arc;

use crate::{realdebrid, Capabilities, ClientError, ClientResult, Provider, PutioApiClient};

/// The provider used when the config names none
pub const DEFAULT_PROVIDER: &str = "putio";

/// A provider this build can use
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderInfo {
    /// The name in `[provider] name`
    pub name: &'static str,
    /// The name people know it by
    pub label: &'static str,
    /// What it can do beyond the core operations
    pub capabilities: Capabilities,
}

/// Every provider this build can use. The next provider is registered here and in
/// [`connect`].
pub const PROVIDERS: &[ProviderInfo] = &[
    ProviderInfo {
        name: "putio",
        label: "Put.io",
        capabilities: Capabilities::PUTIO,
    },
    // Experimental: written from the API documentation, never run against an account
    ProviderInfo {
        name: realdebrid::NAME,
        label: realdebrid::LABEL,
        capabilities: realdebrid::CAPABILITIES,
    },
];

/// The provider called `name`, if this build has it
pub fn provider_info(name: &str) -> Option<&'static ProviderInfo> {
    PROVIDERS.iter().find(|p| p.name == name)
}

/// The names `[provider] name` accepts
pub fn provider_names() -> Vec<&'static str> {
    PROVIDERS.iter().map(|p| p.name).collect()
}

/// How to sign in to a provider
#[derive(Clone)]
pub enum Credentials {
    /// An OAuth or API token
    Token(String),
    /// A user name and an app password
    AppPassword {
        /// User name or email
        username: String,
        /// App-specific password
        password: String,
    },
    /// Real-Debrid's device sign-in: a token that is renewed, and who is told when
    Device {
        /// The token and what renews it
        signin: realdebrid::device::Signin,
        /// Called with each renewed sign-in, so it can be saved
        saved: Option<realdebrid::device::SigninSaved>,
    },
}

/// Make the provider called `name`, signed in with `credentials`
///
/// The only place a provider is constructed for the running program. An unknown name
/// is an error that lists the known ones.
pub fn connect(name: &str, credentials: Credentials) -> ClientResult<Arc<dyn Provider>> {
    connect_with(name, credentials, Options::default())
}

/// What a provider is made with besides its sign-in
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Real-Debrid: what to do with torrents putio-sync did not add (071, FR-018)
    pub existing: crate::Existing,
}

/// [`connect`] with [`Options`]
pub fn connect_with(
    name: &str,
    credentials: Credentials,
    options: Options,
) -> ClientResult<Arc<dyn Provider>> {
    match name {
        "putio" => Ok(Arc::new(connect_putio(credentials)?)),
        realdebrid::NAME => match credentials {
            Credentials::Token(token) => Ok(Arc::new(
                realdebrid::RealDebrid::new(token).with_existing(options.existing),
            )),
            Credentials::Device { signin, saved } => Ok(Arc::new(
                realdebrid::RealDebrid::new(signin.token.clone())
                    .with_signin(signin, saved)
                    .with_existing(options.existing),
            )),
            Credentials::AppPassword { .. } => Err(ClientError::AuthError(
                "Real-Debrid signs in with an API token: set [auth] token".to_string(),
            )),
        },
        other => Err(unknown_provider(other)),
    }
}

/// The Put.io client for `credentials`. A Real-Debrid code sign-in is refused: its
/// token would be sent to Put.io.
pub fn connect_putio(credentials: Credentials) -> ClientResult<PutioApiClient> {
    match credentials {
        Credentials::Token(token) => Ok(PutioApiClient::new(token)),
        Credentials::Device { .. } => Err(ClientError::AuthError(
            "Put.io signs in with a token or a password, not a Real-Debrid code sign-in"
                .to_string(),
        )),
        Credentials::AppPassword { username, password } => {
            Ok(PutioApiClient::with_credentials(username, password))
        }
    }
}

/// The error for a provider name this build does not have
pub fn unknown_provider(name: &str) -> ClientError {
    ClientError::InternalError(unknown_provider_message(name))
}

/// What to say about a provider name this build does not have
pub fn unknown_provider_message(name: &str) -> String {
    format!(
        "unknown provider \"{name}\" in [provider] name; this version supports: {}",
        provider_names().join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn putio_is_the_default_and_real_debrid_is_the_other_provider() {
        assert_eq!(DEFAULT_PROVIDER, "putio");
        assert_eq!(provider_names(), ["putio", "real-debrid"]);
        let putio = provider_info(DEFAULT_PROVIDER).unwrap();
        assert_eq!(putio.label, "Put.io");
        assert_eq!(putio.capabilities, Capabilities::PUTIO);
    }

    #[test]
    fn connect_makes_putio_and_refuses_any_other_name() {
        let provider = connect("putio", Credentials::Token("t".into())).unwrap();
        assert_eq!(provider.name(), "putio");
        assert!(provider.as_putio().is_some());

        for name in ["alldebrid", "fake", "Putio", ""] {
            assert!(provider_info(name).is_none(), "{name}");
            let error = connect(name, Credentials::Token("t".into()))
                .err()
                .expect("not a provider");
            let message = error.to_string();
            assert!(message.contains("unknown provider"), "{message}");
            assert!(message.contains("putio"), "{message}");
        }
    }
}
