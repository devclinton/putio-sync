//! Real-Debrid's device sign-in (feature 071, step 6): a code the person types at
//! real-debrid.com, instead of a pasted API token. **Experimental** like the rest of
//! this provider: written from the API documentation and checked against a mock server
//! only.
//!
//! The steps, as the documentation's "workflow for opensource apps" gives them:
//!
//! 1. [`start`]: `GET /oauth/v2/device/code` answers a code to show and where to type it.
//! 2. [`check`], every few seconds: `GET /oauth/v2/device/credentials` is an error
//!    until the person has agreed, then a client id and secret made for this install;
//!    `POST /oauth/v2/token` exchanges them for an access token and a refresh token.
//! 3. [`renew`]: the access token runs out (in about an hour); the same `POST` with the
//!    refresh token as `code` answers a new one.
//!
//! What the documentation does not say, and this code assumes: the credentials call
//! answers a 4xx while the person has not agreed yet, and a refresh token keeps working
//! after it has been used.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use super::{default_base, error_for, parse};
use crate::{ClientError, ClientResult};

/// The client id Real-Debrid publishes for open source programs
pub const CLIENT_ID: &str = "X245A4XAIBGVM";
/// The one grant type the token endpoint takes, for a new sign-in and for a renewal
const GRANT: &str = "http://oauth.net/grant_type/device/1.0";

/// Where the sign-in endpoints are for the API at `api_base`: beside `/rest/1.0`
pub fn oauth_base(api_base: &str) -> String {
    let base = api_base.trim_end_matches('/');
    let root = base.strip_suffix("/rest/1.0").unwrap_or(base);
    format!("{root}/oauth/v2")
}

fn base_of(api_base: Option<&str>) -> String {
    oauth_base(&api_base.map(str::to_string).unwrap_or_else(default_base))
}

fn http() -> ClientResult<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()?)
}

/// Seconds since 1970
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn five() -> u64 {
    5
}

/// What [`start`] answers: the code to show, and the one to keep
#[derive(Clone, Deserialize)]
pub struct DeviceCode {
    /// Kept by the program and given to [`check`]
    pub device_code: String,
    /// What the person types
    pub user_code: String,
    /// Seconds to wait between two [`check`] calls
    #[serde(default = "five")]
    pub interval: u64,
    /// Seconds until the code stops working
    #[serde(default)]
    pub expires_in: u64,
    /// Where the person types the code
    pub verification_url: String,
}

/// A device sign-in: the access token and what renews it. Never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct Signin {
    /// The access token, sent with every API call
    pub token: String,
    /// The client id made for this install
    pub client_id: String,
    /// Its secret
    pub client_secret: String,
    /// What a new access token is asked for with
    pub refresh_token: String,
    /// When the access token runs out, in seconds since 1970; `0` when not known
    pub expires_at: i64,
}

impl std::fmt::Debug for Signin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Signin")
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

/// Called with each renewed sign-in, so it can be saved
pub type SigninSaved = std::sync::Arc<dyn Fn(&Signin) + Send + Sync>;

#[derive(Deserialize)]
struct ClientCredentials {
    client_id: String,
    client_secret: String,
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    #[serde(default)]
    expires_in: i64,
    #[serde(default)]
    refresh_token: String,
}

/// Start a device sign-in. `api_base` is the API's address when it is not the real one
/// (a test's mock server).
pub async fn start(api_base: Option<&str>) -> ClientResult<DeviceCode> {
    let response = http()?
        .get(format!("{}/device/code", base_of(api_base)))
        .query(&[("client_id", CLIENT_ID), ("new_credentials", "yes")])
        .send()
        .await?;
    let status = response.status();
    let text = response.text().await?;
    if !status.is_success() {
        return Err(error_for(status, &text));
    }
    let code: DeviceCode = parse(&text)?;
    if code.device_code.is_empty() || code.user_code.is_empty() {
        return Err(ClientError::ApiError(
            "Real-Debrid answered a device sign-in without a code".to_string(),
        ));
    }
    Ok(code)
}

/// Ask whether the person has typed the code yet: `None` while they have not, the
/// sign-in once they have.
pub async fn check(api_base: Option<&str>, device_code: &str) -> ClientResult<Option<Signin>> {
    let base = base_of(api_base);
    let response = http()?
        .get(format!("{base}/device/credentials"))
        .query(&[("client_id", CLIENT_ID), ("code", device_code)])
        .send()
        .await?;
    let status = response.status();
    let text = response.text().await?;
    if status.is_client_error() {
        // A code that ran out, or an app that is not allowed, will not pass by waiting
        let lower = text.to_lowercase();
        if status == reqwest::StatusCode::UNAUTHORIZED
            || lower.contains("expired")
            || lower.contains("denied")
        {
            return Err(error_for(status, &text));
        }
        // "An error message until the user has entered the code"
        return Ok(None);
    }
    if !status.is_success() {
        return Err(error_for(status, &text));
    }
    let made: ClientCredentials = parse(&text)?;
    let tokens = token(&base, &made.client_id, &made.client_secret, device_code).await?;
    Ok(Some(signin(made.client_id, made.client_secret, tokens, "")))
}

/// A new access token for `signin`, asked for with its refresh token
pub async fn renew(api_base: Option<&str>, old: &Signin) -> ClientResult<Signin> {
    let base = base_of(api_base);
    let tokens = token(
        &base,
        &old.client_id,
        &old.client_secret,
        &old.refresh_token,
    )
    .await?;
    Ok(signin(
        old.client_id.clone(),
        old.client_secret.clone(),
        tokens,
        &old.refresh_token,
    ))
}

fn signin(client_id: String, client_secret: String, tokens: Tokens, old_refresh: &str) -> Signin {
    Signin {
        token: tokens.access_token,
        client_id,
        client_secret,
        // An answer without one keeps the one that was used
        refresh_token: if tokens.refresh_token.is_empty() {
            old_refresh.to_string()
        } else {
            tokens.refresh_token
        },
        expires_at: if tokens.expires_in > 0 {
            now() + tokens.expires_in
        } else {
            0
        },
    }
}

async fn token(base: &str, client_id: &str, secret: &str, code: &str) -> ClientResult<Tokens> {
    let response = http()?
        .post(format!("{base}/token"))
        .form(&[
            ("client_id", client_id),
            ("client_secret", secret),
            ("code", code),
            ("grant_type", GRANT),
        ])
        .send()
        .await?;
    let status = response.status();
    let text = response.text().await?;
    if !status.is_success() {
        return Err(error_for(status, &text));
    }
    let tokens: Tokens = parse(&text)?;
    if tokens.access_token.is_empty() {
        return Err(ClientError::ApiError(
            "Real-Debrid answered a sign-in without a token".to_string(),
        ));
    }
    Ok(tokens)
}
