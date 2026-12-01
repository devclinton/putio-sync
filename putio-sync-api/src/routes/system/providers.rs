//! Provider routes (feature 071): the Settings › Providers card
//!
//! - GET /providers - Every provider this version has: in use or not, signed in or not,
//!   the default one, and what each can do. Never a token.
//! - PUT /providers - `{"default": "<name>"}`: make a signed-in provider the default one
//!   (needs a restart)
//! - GET /providers/:name/usage - How much of that account is in use; a provider without
//!   a storage quota says what it limits instead
//! - PUT /providers/:name/token - `{"token": "…"}`: check a pasted token with the
//!   provider and save it. A provider in use takes it at once; one not in use yet needs
//!   a restart.
//! - DELETE /providers/:name - Sign out of a provider that is not the default one: its
//!   token and what renewed it are removed and it is switched off (needs a restart)
//!
//! A token is written to the config file key by key ([`Config::edit_sign_ins`]), the way
//! `putio-sync login` writes it, so the rest of the file stays as it is.

use crate::error::ApiError;
use crate::AppState;
use axum::{
    extract::{rejection::JsonRejection, Path, State},
    routing::{get, put},
    Json, Router,
};
use putio_sync_client::{
    each, named, provider_info, realdebrid, Capabilities, PutioApiClient, Usage, PROVIDERS,
};
use putio_sync_core::config::Config;
use serde::{Deserialize, Serialize};

/// Create the providers router
pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list).put(set_default))
        .route("/:name", axum::routing::delete(sign_out))
        .route("/:name/usage", get(usage))
        .route("/:name/token", put(set_token))
}

/// One row of the card
#[derive(Debug, Serialize)]
pub struct ProviderRow {
    pub name: String,
    pub label: String,
    pub capabilities: Capabilities,
    /// New transfers go here unless something chooses another
    pub default: bool,
    /// Running in this process now
    pub in_use: bool,
    /// The config holds a token for it
    pub signed_in: bool,
    /// Signed in with a code, so its token is renewed (Real-Debrid)
    pub renewed: bool,
    /// Signed in but switched off with `enabled = false`
    pub switched_off: bool,
}

#[derive(Debug, Serialize)]
pub struct ProvidersView {
    pub providers: Vec<ProviderRow>,
}

/// What a change answers: what happened, and whether a restart is needed for it
#[derive(Debug, Serialize)]
pub struct Changed {
    pub message: String,
    pub restart: bool,
    #[serde(flatten)]
    pub view: ProvidersView,
}

fn trimmed(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|v| !v.is_empty())
}

fn rows(state: &AppState, config: &Config) -> ProvidersView {
    let running: Vec<&'static str> = each(&*state.client).iter().map(|p| p.name()).collect();
    let mut names: Vec<&str> = PROVIDERS.iter().map(|p| p.name).collect();
    // A provider in use that this list does not name (a test's stand-in)
    names.extend(
        running
            .iter()
            .filter(|n| !names.contains(n))
            .copied()
            .collect::<Vec<_>>(),
    );
    let providers = names
        .into_iter()
        .map(|name| {
            let section = config.providers.get(name);
            let default = config.provider.name == name;
            let signed_in = if default {
                config.auth.as_ref().is_some_and(|a| {
                    trimmed(a.token.as_deref()).is_some()
                        || (a.username.is_some() && a.password.is_some())
                })
            } else {
                section.is_some_and(|s| trimmed(s.token.as_deref()).is_some())
            };
            let (label, capabilities) = match provider_info(name) {
                Some(info) => (info.label.to_string(), info.capabilities),
                None => (
                    name.to_string(),
                    named(&*state.client, name)
                        .map(|p| p.capabilities())
                        .unwrap_or_default(),
                ),
            };
            ProviderRow {
                name: name.to_string(),
                label,
                capabilities,
                default,
                in_use: running.contains(&name),
                signed_in,
                renewed: section.is_some_and(|s| trimmed(s.refresh_token.as_deref()).is_some()),
                switched_off: !default && signed_in && section.is_some_and(|s| !s.enabled),
            }
        })
        .collect();
    ProvidersView { providers }
}

/// GET /providers
async fn list(State(state): State<AppState>) -> Json<ProvidersView> {
    let config = state.config.read().await;
    Json(rows(&state, &config))
}

/// GET /providers/:name/usage. 404 for a provider not in use.
async fn usage(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Usage>, ApiError> {
    let provider = named(&*state.client, &name)
        .map_err(|_| ApiError::NotFound(format!("{name} is not a provider in use")))?;
    // The provider not answering is not this server's fault
    let usage = provider
        .usage()
        .await
        .map_err(|e| ApiError::BadGateway(format!("{} did not answer: {e}", provider.name())))?;
    Ok(Json(usage))
}

fn label_of(name: &str) -> Result<&'static str, ApiError> {
    provider_info(name)
        .map(|info| info.label)
        .ok_or_else(|| ApiError::NotFound(format!("unknown provider \"{name}\"")))
}

/// Check `token` with the provider `name`: 400 when it refuses it, 503 when it cannot
/// be reached
async fn check(state: &AppState, name: &str, token: &str) -> Result<(), ApiError> {
    let label = label_of(name)?;
    let base = state.provider_bases.get(name).map(String::as_str);
    let refused = || ApiError::BadRequest(format!("{label} refused the token"));
    let unreachable = |e: &dyn std::fmt::Display| {
        ApiError::ServiceUnavailable(format!("{label} could not be reached: {e}"))
    };
    if name == realdebrid::NAME {
        return match realdebrid::check_token(token, base).await {
            Ok(_) => Ok(()),
            Err(e) if e.is_unauthorized() => Err(refused()),
            Err(e) => Err(unreachable(&e)),
        };
    }
    let client = match base {
        Some(base) => PutioApiClient::with_base_url(token.to_string(), base.to_string()),
        None => PutioApiClient::new(token.to_string()),
    };
    let probe = client.probe_account().await;
    if probe.unauthorized() {
        return Err(refused());
    }
    probe.result.map(|_| ()).map_err(|e| unreachable(&e))
}

/// Apply `change` to the running config and to the file, keeping it only when the
/// result is valid and written. The daemon is told, so a provider in use takes a new
/// token without a restart.
async fn save(state: &AppState, change: impl Fn(&mut Config)) -> Result<(), ApiError> {
    let mut config = state.config.write().await;
    let mut candidate = config.clone();
    change(&mut candidate);
    candidate.validate().map_err(super::settings::invalid)?;
    if let Some(path) = &state.config_path {
        Config::edit_sign_ins(path.as_ref(), &change)
            .map_err(|e| ApiError::InternalError(e.to_string()))?;
    }
    putio_sync_core::log_redact::set_secrets(candidate.secret_values());
    *config = candidate;
    state
        .hub
        .publish(config.clone(), putio_sync_core::config_hub::Source::Api);
    Ok(())
}

async fn changed(state: &AppState, message: String, restart: bool) -> Json<Changed> {
    let config = state.config.read().await;
    Json(Changed {
        message,
        restart,
        view: rows(state, &config),
    })
}

#[derive(Debug, Deserialize)]
struct TokenRequest {
    token: String,
}

/// PUT /providers/:name/token
async fn set_token(
    State(state): State<AppState>,
    Path(name): Path<String>,
    request: Result<Json<TokenRequest>, JsonRejection>,
) -> Result<Json<Changed>, ApiError> {
    let Json(request) = request.map_err(|r| ApiError::BadRequest(r.body_text()))?;
    let token = request.token.trim().to_string();
    if token.is_empty() {
        return Err(ApiError::BadRequest("Paste a token first".into()));
    }
    let label = label_of(&name)?;
    {
        let config = state.config.read().await;
        if config.provider.name == name
            && config
                .auth
                .as_ref()
                .is_some_and(|a| a.token.is_none() && a.username.is_some())
        {
            return Err(ApiError::BadRequest(format!(
                "{label} signs in with a username and password here; change that in the config file"
            )));
        }
    }
    check(&state, &name, &token).await?;
    save(&state, |config| config.set_provider_token(&name, &token)).await?;
    // A provider in use takes it now; the daemon's own copy follows the published config
    let live = named(&*state.client, &name).ok();
    if let Some(provider) = live {
        provider.set_token(token.clone());
    }
    let message = if live.is_some() {
        format!("{label} token saved and in use.")
    } else {
        format!("{label} token saved. Restart putio-sync to start using {label}.")
    };
    Ok(changed(&state, message, live.is_none()).await)
}

/// DELETE /providers/:name
async fn sign_out(
    State(state): State<AppState>,
    Path(name): Path<String>,
) -> Result<Json<Changed>, ApiError> {
    let label = label_of(&name)?;
    {
        let config = state.config.read().await;
        if config.provider.name == name {
            return Err(ApiError::BadRequest(format!(
                "{label} is the default provider; make another one the default first"
            )));
        }
        if !config.providers.contains_key(&name) {
            return Err(ApiError::NotFound(format!("{label} is not signed in")));
        }
    }
    save(&state, |config| {
        if let Some(section) = config.providers.get_mut(&name) {
            section.enabled = false;
            section.token = None;
            section.client_id = None;
            section.client_secret = None;
            section.refresh_token = None;
            section.token_expires_at = None;
        }
        // A watch folder or a category sent to it goes to the default provider again
        if config.watch.provider.as_deref() == Some(name.as_str()) {
            config.watch.provider = None;
        }
        for category in config.arr.categories.values_mut() {
            if category.provider.as_deref() == Some(name.as_str()) {
                category.provider = None;
            }
        }
    })
    .await?;
    let in_use = named(&*state.client, &name).is_ok();
    let message = if in_use {
        format!("Signed out of {label}. Restart putio-sync to stop using it.")
    } else {
        format!("Signed out of {label}.")
    };
    Ok(changed(&state, message, in_use).await)
}

#[derive(Debug, Deserialize)]
struct DefaultRequest {
    default: String,
}

/// PUT /providers `{"default": "<name>"}`. The old default's token moves to its own
/// `[providers.<name>]` section and the new one's to `[auth]`, so both stay signed in.
async fn set_default(
    State(state): State<AppState>,
    request: Result<Json<DefaultRequest>, JsonRejection>,
) -> Result<Json<Changed>, ApiError> {
    let Json(request) = request.map_err(|r| ApiError::BadRequest(r.body_text()))?;
    let name = request.default;
    let label = label_of(&name)?;
    {
        let config = state.config.read().await;
        if config.provider.name == name {
            return Ok(changed(
                &state,
                format!("{label} is already the default provider."),
                false,
            )
            .await);
        }
        config
            .providers
            .get(&name)
            .and_then(|s| trimmed(s.token.as_deref()))
            .ok_or_else(|| ApiError::BadRequest(format!("Sign in to {label} first")))?;
        config
            .auth
            .as_ref()
            .and_then(|a| trimmed(a.token.as_deref()))
            .ok_or_else(|| {
                ApiError::BadRequest(
                    "The default provider signs in without a token; change the default in the config file"
                        .into(),
                )
            })?;
    }
    // The tokens are read from the config being changed (the file, then memory), so a
    // token renewed since the checks above is the one moved
    save(&state, |config| {
        let tokens = (
            config
                .auth
                .as_ref()
                .and_then(|a| trimmed(a.token.as_deref()))
                .map(str::to_string),
            config
                .providers
                .get(&name)
                .and_then(|s| trimmed(s.token.as_deref()))
                .map(str::to_string),
        );
        let (Some(old_token), Some(new_token)) = tokens else {
            return;
        };
        let old = std::mem::replace(&mut config.provider.name, name.clone());
        let section = config.providers.entry(old).or_default();
        section.enabled = true;
        section.token = Some(old_token);
        if let Some(section) = config.providers.get_mut(&name) {
            section.token = None;
        }
        config.auth = Some(putio_sync_core::config::AuthConfig::with_token(new_token));
    })
    .await?;
    Ok(changed(
        &state,
        format!("{label} is the default provider after a restart."),
        true,
    )
    .await)
}
