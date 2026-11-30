//! Login command implementation
//!
//! Implements OAuth 2.0 Authorization Code Flow for obtaining access tokens from Put.io

use anyhow::{anyhow, Context, Result};
use axum::{extract::Query, response::Html, routing::get, Router};
use putio_sync_client::PutioApiClient;
use putio_sync_core::config::{AuthConfig, Config};
use putio_sync_core::t;
use serde::Deserialize;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::oneshot;
use tracing::{debug, info};

/// Put.io OAuth authorization endpoint
const PUTIO_AUTH_URL: &str = "https://api.put.io/v2/oauth2/authenticate";

/// Put.io OAuth token endpoint
const PUTIO_TOKEN_URL: &str = "https://api.put.io/v2/oauth2/access_token";

/// OAuth callback query parameters
#[derive(Debug, Deserialize)]
struct AuthCallbackParams {
    code: String,
    #[allow(dead_code)]
    state: String,
}

/// Put.io token response
#[derive(Debug, Deserialize)]
struct PutioTokenResponse {
    access_token: String,
}

/// Execute the login command using OAuth 2.0 flow
///
/// # Arguments
///
/// * `no_save` - Whether to skip saving the token to config file (saves by default)
/// * `no_browser` - Whether to skip opening the browser automatically
/// * `config_path` - Optional custom config file path
///
/// # Examples
///
/// ```no_run
/// # use putio_sync_cli::commands::execute_login;
/// # async fn example() {
/// // Login and save token (default behavior)
/// execute_login(false, false, None).await.unwrap();
///
/// // Login without opening browser
/// execute_login(false, true, None).await.unwrap();
/// # }
/// ```
pub async fn execute_login(
    no_save: bool,
    no_browser: bool,
    config_path: Option<PathBuf>,
) -> Result<()> {
    // This is Put.io's sign-in. A config that names another provider is told so
    // before a browser opens (feature 069); no config yet means Put.io.
    let existing = config_path
        .clone()
        .or_else(|| Config::default_path().ok())
        .filter(|path| path.exists())
        .and_then(|path| Config::load(&path).ok());
    if let Some(config) = &existing {
        crate::commands::putio_only(&config.provider, &[])?;
    }
    println!("\n{}\n", t!("=== Put.io OAuth Token Helper ==="));
    println!(
        "{}",
        t!("This command will help you obtain an OAuth token from Put.io using OAuth 2.0.")
    );
    println!();

    // Load OAuth configuration from .env file
    let oauth_config = load_oauth_config()?;

    // Generate authorization URL
    let (auth_url, csrf_token) = build_authorize_url(&oauth_config)?;

    println!("{}", t!("Step 1: Starting local callback server"));
    println!("-------------------------------");
    println!(
        "{}",
        t!("Starting server on {0}...", oauth_config.redirect_uri)
    );

    // Parse redirect URI to get port
    let port = extract_port(&oauth_config.redirect_uri)?;
    let addr = SocketAddr::from(([127, 0, 0, 1], port));

    // Create channel to receive authorization code
    let (tx, rx) = oneshot::channel::<Result<String>>();

    // Start callback server
    let app = create_callback_app(tx, csrf_token);

    // Bind TCP listener
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .context("Failed to bind to address")?;

    let server_handle = tokio::spawn(async move {
        axum::serve(listener, app)
            .await
            .context("Failed to start callback server")
    });

    println!("{}\n", t!("✓ Server started successfully!"));

    // Open browser to authorization URL
    println!("{}", t!("Step 2: Authorize putio-sync"));
    println!("-------------------------------");
    if !no_browser {
        println!("{}", t!("Opening browser to Put.io authorization page..."));
        if let Err(e) = open::that(auth_url.as_str()) {
            eprintln!(
                "{}",
                t!("Warning: Could not open browser automatically: {0}", e)
            );
            println!("{}", t!("Please manually visit this URL:"));
            println!("{}", auth_url);
        } else {
            println!("{}", t!("✓ Browser opened successfully!"));
        }
    } else {
        println!("{}", t!("Please visit this URL to authorize putio-sync:"));
        println!("{}", auth_url);
    }
    println!();
    println!("{}", t!("Waiting for authorization..."));

    // Wait for authorization code
    let auth_code = rx
        .await
        .context("Failed to receive authorization code")?
        .context("Authorization failed")?;

    println!("{}\n", t!("✓ Authorization received!"));

    // Exchange authorization code for access token
    println!("{}", t!("Step 3: Exchanging code for access token"));
    println!("-------------------------------");

    // Put.io uses a non-standard OAuth implementation with GET instead of POST
    // Build the token exchange URL with query parameters
    let token_url = format!(
        "{}?client_id={}&client_secret={}&grant_type=authorization_code&redirect_uri={}&code={}",
        PUTIO_TOKEN_URL,
        urlencoding::encode(&oauth_config.client_id),
        urlencoding::encode(&oauth_config.client_secret),
        urlencoding::encode(&oauth_config.redirect_uri),
        urlencoding::encode(&auth_code)
    );

    debug!("Exchanging authorization code for token");

    // Make GET request to exchange code for token
    let http_client = reqwest::Client::new();
    let response = http_client
        .get(&token_url)
        .send()
        .await
        // The URL carries the client secret and the code
        .map_err(|e| e.without_url())
        .context("Failed to send token exchange request")?;

    let status = response.status();
    let response_text = response
        .text()
        .await
        .context("Failed to read response body")?;

    // A successful body holds the access token, so only its status is logged
    debug!("Token exchange response status {}", status);

    if !status.is_success() {
        tracing::error!(
            "Token exchange failed with status {}: {}",
            status,
            response_text
        );
        return Err(anyhow!(
            "Failed to exchange authorization code for token: HTTP {} - {}",
            status,
            response_text
        ));
    }

    let token_response: PutioTokenResponse = serde_json::from_str(&response_text)
        .map_err(|_| anyhow!("Failed to parse the token response from Put.io"))?;

    let access_token = token_response.access_token;

    println!("{}\n", t!("✓ Access token received!"));

    // Verify token works
    println!("{}", t!("Step 4: Verifying token"));
    println!("-------------------------------");

    let api_client = PutioApiClient::new(access_token.clone());

    // Try to get account info to verify token and display info
    match api_client.get_account_info().await {
        Ok(info) => {
            println!("{}", t!("✓ Token verified successfully!"));
            println!("\n{}", t!("Account Information:"));
            println!("  {}", t!("Username: {0}", info.username));
            println!("  {}", t!("Email: {0}", info.mail));
        }
        Err(e) => {
            tracing::error!("Token verification failed: {:?}", e);
            return Err(anyhow!("Token verification failed: {}", e));
        }
    }

    println!();

    // Save token by default (unless --no-save is specified)
    if !no_save {
        println!("{}", t!("Step 5: Saving token"));
        println!("-------------------------------");

        let config_file_path = determine_config_path(config_path)?;
        debug!("Config path: {}", config_file_path.display());

        // Load existing config or create a new one
        let mut config = load_or_create_config(&config_file_path)?;

        // Update config with new token
        config.auth = Some(AuthConfig::with_token(access_token));

        // Save config to file (with 0600 permissions on Unix)
        info!("Saving configuration...");
        config
            .save(&config_file_path)
            .context("Failed to save configuration")?;

        println!(
            "{}",
            t!("✓ Token saved to: {0}", config_file_path.display())
        );
        println!();
        println!("{}", t!("✓ All done! You can now use putio-sync commands."));
    } else {
        println!("{}", t!("Token verified but not saved."));
        println!("{}", t!("Your access token is:"));
        println!("{}", access_token);
        println!();
        println!(
            "{}",
            t!("To save it, run `putio-sync login` without --no-save.")
        );
    }

    // Shutdown server
    server_handle.abort();

    Ok(())
}

/// OAuth configuration loaded from .env
#[derive(Debug)]
struct OAuthConfig {
    client_id: String,
    client_secret: String,
    redirect_uri: String,
}

/// Load OAuth configuration from .env file
fn load_oauth_config() -> Result<OAuthConfig> {
    // Try to load .env file - it's only required for the login command
    dotenvy::dotenv().ok(); // Don't error if .env doesn't exist

    let client_id = std::env::var("PUTIO_CLIENT_ID")
        .context("PUTIO_CLIENT_ID not found. For the login command, create a .env file in the project root with PUTIO_CLIENT_ID, PUTIO_CLIENT_SECRET, and PUTIO_REDIRECT_URI environment variables.")?;

    let client_secret = std::env::var("PUTIO_CLIENT_SECRET")
        .context("PUTIO_CLIENT_SECRET not found. For the login command, create a .env file in the project root with PUTIO_CLIENT_ID, PUTIO_CLIENT_SECRET, and PUTIO_REDIRECT_URI environment variables.")?;

    let redirect_uri = std::env::var("PUTIO_REDIRECT_URI")
        .context("PUTIO_REDIRECT_URI not found. For the login command, create a .env file in the project root with PUTIO_CLIENT_ID, PUTIO_CLIENT_SECRET, and PUTIO_REDIRECT_URI environment variables.")?;

    Ok(OAuthConfig {
        client_id,
        client_secret,
        redirect_uri,
    })
}

/// Build the authorization URL (response_type=code, client_id, redirect_uri, scope=*,
/// state) and the random CSRF state it carries
fn build_authorize_url(config: &OAuthConfig) -> Result<(url::Url, String)> {
    let state = new_csrf_token()?;
    let mut url = url::Url::parse(PUTIO_AUTH_URL).context("Invalid authorization URL")?;
    // Reject a redirect URI that isn't a URL before it goes in the query
    url::Url::parse(&config.redirect_uri).context("Invalid redirect URI")?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &config.client_id)
        .append_pair("state", &state)
        .append_pair("redirect_uri", &config.redirect_uri)
        .append_pair("scope", "*");
    Ok((url, state))
}

/// 128 random bits, base64url without padding
fn new_csrf_token() -> Result<String> {
    use base64::Engine;
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes)
        .map_err(|e| anyhow!("No random bytes for the CSRF token: {e}"))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

/// Extract port from redirect URI
fn extract_port(redirect_uri: &str) -> Result<u16> {
    let url = url::Url::parse(redirect_uri).context("Invalid redirect URI format")?;

    url.port().ok_or_else(|| {
        anyhow!("Redirect URI must include a port (e.g., http://localhost:29876/auth/callback)")
    })
}

/// Create callback HTTP app
fn create_callback_app(tx: oneshot::Sender<Result<String>>, expected_state: String) -> Router {
    let tx = Arc::new(tokio::sync::Mutex::new(Some(tx)));
    let expected_state = Arc::new(expected_state);

    Router::new().route(
        "/auth/callback",
        get(move |Query(params): Query<AuthCallbackParams>| {
            let tx = tx.clone();
            let expected_state = expected_state.clone();

            async move {
                // Verify CSRF token
                if params.state != *expected_state {
                    let _ = tx
                        .lock()
                        .await
                        .take()
                        .map(|tx| tx.send(Err(anyhow!("CSRF token mismatch"))));

                    return Html(
                        "<html><body><h1>Error</h1><p>CSRF token mismatch. Please try again.</p></body></html>"
                    );
                }

                // Send authorization code
                let _ = tx
                    .lock()
                    .await
                    .take()
                    .map(|tx| tx.send(Ok(params.code)));

                Html(
                    "<html><body><h1>Authorization Successful!</h1><p>You can close this window and return to the terminal.</p></body></html>"
                )
            }
        }),
    )
}

/// Determine the config file path to use
fn determine_config_path(config_path: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(path) = config_path {
        Ok(path)
    } else {
        Config::default_path().context("Failed to determine default config path")
    }
}

/// Load existing config or create a new default config
fn load_or_create_config(config_path: &PathBuf) -> Result<Config> {
    // Ensure parent directory exists
    if let Some(parent) = config_path.parent() {
        if !parent.exists() {
            debug!("Creating parent directory: {}", parent.display());
            std::fs::create_dir_all(parent).context("Failed to create config directory")?;
        }
    }

    if config_path.exists() {
        debug!("Loading existing config from: {}", config_path.display());
        match Config::load(config_path) {
            Ok(config) => Ok(config),
            Err(e) => {
                debug!(
                    "Failed to load existing config: {}, using default config",
                    e
                );
                // If config is corrupted or empty, use default
                Ok(Config::default())
            }
        }
    } else {
        debug!("Creating new config (file does not exist)");
        Ok(Config::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> OAuthConfig {
        OAuthConfig {
            client_id: "id 1".into(),
            client_secret: "secret".into(),
            redirect_uri: "http://localhost:29876/auth/callback".into(),
        }
    }

    #[test]
    fn authorize_url_carries_oauth_parameters() {
        let (url, state) = build_authorize_url(&config()).unwrap();
        let pairs: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(url.path(), "/v2/oauth2/authenticate");
        assert_eq!(pairs["response_type"], "code");
        assert_eq!(pairs["client_id"], "id 1");
        assert_eq!(
            pairs["redirect_uri"],
            "http://localhost:29876/auth/callback"
        );
        assert_eq!(pairs["scope"], "*");
        assert_eq!(pairs["state"], state);
        assert!(!url.as_str().contains("secret"));
    }

    #[test]
    fn csrf_tokens_differ() {
        assert_ne!(new_csrf_token().unwrap(), new_csrf_token().unwrap());
    }
}
