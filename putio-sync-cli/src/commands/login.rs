//! Login command implementation
//!
//! Implements OAuth 2.0 Authorization Code Flow for obtaining access tokens from Put.io

use anyhow::{anyhow, bail, Context, Result};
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
/// execute_login(false, false, None, false, None).await.unwrap();
///
/// // Login without opening browser
/// execute_login(false, true, None, false, None).await.unwrap();
/// # }
/// ```
pub async fn execute_login(
    no_save: bool,
    no_browser: bool,
    provider: Option<String>,
    device: bool,
    config_path: Option<PathBuf>,
) -> Result<()> {
    // This is Put.io's sign-in. A config that names another provider is told so
    // before a browser opens (feature 069); no config yet means Put.io.
    // A config that is there but does not load stops the sign-in here, before a browser
    // opens: signing in saves the file, and would replace it.
    let existing = match config_path
        .clone()
        .or_else(|| Config::default_path().ok())
        .filter(|path| path.exists())
    {
        Some(path) => Some(load_for_sign_in(&path)?),
        None => None,
    };
    // `--provider`: the install's default provider signs in as it always did; another
    // one is added beside it (feature 071)
    let default = existing
        .as_ref()
        .map_or(putio_sync_client::DEFAULT_PROVIDER, |c| {
            c.provider.name.as_str()
        });
    if let Some(name) = provider.as_deref().filter(|name| *name != default) {
        let Some(info) = putio_sync_client::provider_info(name) else {
            bail!(
                "unknown provider \"{name}\"; this version supports: {}",
                putio_sync_client::provider_names().join(", ")
            );
        };
        if info.name == putio_sync_client::realdebrid::NAME {
            // With no config yet there is nothing to sit beside: Real-Debrid becomes the
            // install's provider rather than a Put.io config with no Put.io sign-in
            let save_as = match existing {
                Some(_) => SaveAs::Beside,
                None => SaveAs::Default,
            };
            return real_debrid(no_save, config_path, device, save_as).await;
        }
    }
    // Put.io beside another default provider: its own sign-in, saved to its section
    let beside = provider.as_deref() == Some(putio_sync_client::DEFAULT_PROVIDER)
        && default != putio_sync_client::DEFAULT_PROVIDER;
    if let Some(config) = existing.as_ref().filter(|_| !beside) {
        // Real-Debrid signs in with a pasted API token (069, T018) or a code typed at
        // real-debrid.com (071)
        if config.provider.name == putio_sync_client::realdebrid::NAME {
            return real_debrid(no_save, config_path, device, SaveAs::Default).await;
        }
        crate::commands::putio_only(&config.provider, &[])?;
    }
    if device {
        bail!("--device is Real-Debrid's sign-in; Put.io signs in through the browser");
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
        info!("Saving configuration...");
        save_putio_token(&config_file_path, access_token, beside)?;

        println!(
            "{}",
            t!("✓ Token saved to: {0}", config_file_path.display())
        );
        println!();
        if beside {
            println!(
                "{}",
                t!("Put.io is now used beside the default provider. Restart putio-sync to start using it.")
            );
        } else {
            println!("{}", t!("✓ All done! You can now use putio-sync commands."));
        }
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

/// Where the pasted token comes from, so a test need not be a terminal
pub(crate) trait TokenSource {
    /// One line holding the token; `None` when the input ended
    fn token(&mut self, prompt: &str) -> Result<Option<String>>;
}

/// The terminal with echo off, or one line of standard input when it is piped
struct TerminalToken;

impl TokenSource for TerminalToken {
    fn token(&mut self, prompt: &str) -> Result<Option<String>> {
        use std::io::{BufRead, IsTerminal};
        if std::io::stdin().is_terminal() {
            return match rpassword::prompt_password(format!("{prompt}: ")) {
                Ok(token) => Ok(Some(token)),
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(None),
                Err(e) => Err(e).context("could not read the token from the terminal"),
            };
        }
        let mut line = String::new();
        if std::io::stdin().lock().read_line(&mut line)? == 0 {
            return Ok(None);
        }
        Ok(Some(line))
    }
}

/// Save a Put.io token: as `[auth]`, or in Put.io's own section when it is used `beside`
/// another default provider
fn save_putio_token(path: &std::path::Path, token: String, beside: bool) -> Result<()> {
    save_sign_in(path, |config| {
        if beside {
            let section = config
                .providers
                .entry(putio_sync_client::DEFAULT_PROVIDER.to_string())
                .or_default();
            section.enabled = true;
            section.token = Some(token);
        } else {
            config.auth = Some(AuthConfig::with_token(token));
        }
    })
}

/// Save a sign-in to the config file at `path`. In a file that is there, `change` is
/// applied to what the file holds and only the sign-in sections are edited, key by key:
/// every other setting, comment and key this version does not know stays as written,
/// and nothing from the environment or from expanded paths is written back. With no
/// file yet, a new private one is written from the defaults.
fn save_sign_in(path: &std::path::Path, change: impl FnOnce(&mut Config)) -> Result<()> {
    if path.exists() {
        // One that does not load is refused with the reason before anything is written
        load_for_sign_in(path)?;
        // The edit keeps the file's mode, and a file written by hand is often readable
        // by others. It is about to hold a token: private first, then written.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                .context("Failed to make the config file private")?;
        }
        return Config::edit_sign_ins(path, change).context("Failed to save configuration");
    }
    let mut config = load_or_create_config(path)?;
    change(&mut config);
    config.save(path).context("Failed to save configuration")
}

/// Where a provider's checked token is saved
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SaveAs {
    /// `[auth] token`: the install's default provider
    Default,
    /// `[providers.<name>] token`: a provider beside the default one (feature 071)
    Beside,
}

/// Real-Debrid's sign-in from the terminal, either way
async fn real_debrid(
    no_save: bool,
    config_path: Option<PathBuf>,
    device: bool,
    save_as: SaveAs,
) -> Result<()> {
    if device {
        return real_debrid_device_login(no_save, config_path, None, save_as, None).await;
    }
    real_debrid_login(no_save, config_path, &mut TerminalToken, None, save_as).await
}

/// `putio-sync login --device` for Real-Debrid: show a code, wait until it has been
/// typed at real-debrid.com, check the account and save the token with what renews it.
/// Nothing secret is printed. `base_url` and `every` (the wait between two checks) are
/// for tests.
pub(crate) async fn real_debrid_device_login(
    no_save: bool,
    config_path: Option<PathBuf>,
    base_url: Option<&str>,
    save_as: SaveAs,
    every: Option<std::time::Duration>,
) -> Result<()> {
    use putio_sync_client::realdebrid::{self, device};
    println!(
        "{}",
        t!("Real-Debrid support is experimental: it has not been tested against a real account.")
    );
    let code = device::start(base_url)
        .await
        .map_err(|e| anyhow!("Could not start the sign-in: {}", e))?;
    println!(
        "{}",
        t!(
            "Go to {0} and type this code: {1}",
            code.verification_url,
            code.user_code
        )
    );
    println!("{}", t!("Waiting for authorization..."));
    let every = every.unwrap_or(std::time::Duration::from_secs(code.interval.max(1)));
    let until = std::time::Instant::now()
        + std::time::Duration::from_secs(if code.expires_in == 0 {
            600
        } else {
            code.expires_in
        });
    let signin = loop {
        tokio::time::sleep(every).await;
        match device::check(base_url, &code.device_code).await {
            Ok(Some(signin)) => break signin,
            Ok(None) if std::time::Instant::now() < until => {}
            Ok(None) => bail!("The code ran out before it was typed. Run the command again."),
            Err(e) => bail!("The sign-in failed: {}", e),
        }
    };
    let account = realdebrid::check_token(&signin.token, base_url)
        .await
        .map_err(|e| anyhow!("Token verification failed: {}", e))?;
    println!("{}", t!("✓ Token verified successfully!"));
    println!("\n{}", t!("Account Information:"));
    println!("  {}", t!("Username: {0}", account.username));
    println!();
    if no_save {
        println!("{}", t!("Token verified but not saved."));
        return Ok(());
    }
    let config_file_path = determine_config_path(config_path)?;
    save_sign_in(&config_file_path, |config| {
        as_default(config, save_as);
        config.set_provider_signin(realdebrid::NAME, &signin);
    })?;
    saved_real_debrid(&config_file_path, save_as)
}

/// Real-Debrid saved as the install's default provider names itself in `[provider]`: a
/// config made by this login would otherwise say Put.io
fn as_default(config: &mut Config, save_as: SaveAs) {
    if save_as == SaveAs::Default {
        config.provider.name = putio_sync_client::realdebrid::NAME.to_string();
    }
}

/// Say where a Real-Debrid sign-in was saved
fn saved_real_debrid(path: &std::path::Path, save_as: SaveAs) -> Result<()> {
    println!("{}", t!("✓ Token saved to: {0}", path.display()));
    if save_as == SaveAs::Beside {
        println!(
            "{}",
            t!("Real-Debrid is now used beside the default provider. Restart putio-sync to start using it.")
        );
    }
    Ok(())
}

/// `putio-sync login` when the config names Real-Debrid: ask for the account's API
/// token, check it with one call to `/user`, and save it as `[auth] token` like a
/// Put.io token (same file, same 0600 mode). The token is never printed. `base_url` is
/// for tests.
pub(crate) async fn real_debrid_login(
    no_save: bool,
    config_path: Option<PathBuf>,
    source: &mut dyn TokenSource,
    base_url: Option<&str>,
    save_as: SaveAs,
) -> Result<()> {
    println!(
        "{}",
        t!("Real-Debrid support is experimental: it has not been tested against a real account.")
    );
    let prompt = t!("Paste your Real-Debrid API token (from https://real-debrid.com/apitoken)");
    let token = source
        .token(&prompt)?
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .ok_or_else(|| anyhow!("No token was given"))?;

    let account = putio_sync_client::realdebrid::check_token(&token, base_url)
        .await
        .map_err(|e| anyhow!("Token verification failed: {}", e))?;
    println!("{}", t!("✓ Token verified successfully!"));
    println!(
        "
{}",
        t!("Account Information:")
    );
    println!("  {}", t!("Username: {0}", account.username));
    println!();

    if no_save {
        println!("{}", t!("Token verified but not saved."));
        return Ok(());
    }
    let config_file_path = determine_config_path(config_path)?;
    save_sign_in(&config_file_path, |config| {
        // A pasted token replaces a device sign-in: nothing renews it
        if let Some(section) = config
            .providers
            .get_mut(putio_sync_client::realdebrid::NAME)
        {
            section.client_id = None;
            section.client_secret = None;
            section.refresh_token = None;
            section.token_expires_at = None;
        }
        as_default(config, save_as);
        match save_as {
            SaveAs::Default => config.auth = Some(AuthConfig::with_token(token)),
            SaveAs::Beside => {
                let section = config
                    .providers
                    .entry(putio_sync_client::realdebrid::NAME.to_string())
                    .or_default();
                section.enabled = true;
                section.token = Some(token);
            }
        }
    })?;
    saved_real_debrid(&config_file_path, save_as)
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

/// The config file a sign-in is about to be saved into. One that does not load is an
/// error, never the defaults: saving those plus the new sign-in over the file would lose
/// every other setting in it.
fn load_for_sign_in(path: &std::path::Path) -> Result<Config> {
    Config::load(path).map_err(|e| {
        anyhow::anyhow!(
            "Could not load config file {}: {e}. Signing in saves this file and would \
             replace it, losing its other settings. Fix the file or move it away, then \
             sign in again.",
            path.display()
        )
    })
}

/// Load existing config or create a new default config
fn load_or_create_config(config_path: &std::path::Path) -> Result<Config> {
    // Ensure parent directory exists
    if let Some(parent) = config_path.parent() {
        if !parent.exists() {
            debug!("Creating parent directory: {}", parent.display());
            std::fs::create_dir_all(parent).context("Failed to create config directory")?;
        }
    }

    if config_path.exists() {
        debug!("Loading existing config from: {}", config_path.display());
        load_for_sign_in(config_path)
    } else {
        debug!("Creating new config (file does not exist)");
        Ok(Config::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Signing in saves the config. Starting from defaults when the file does not load
    /// would replace every other setting in it.
    #[test]
    fn a_config_that_does_not_load_is_an_error_and_is_left_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let broken = "[download\ntarget_directory = \"/data\"\n";
        std::fs::write(&path, broken).unwrap();

        let error = load_or_create_config(&path).unwrap_err().to_string();

        assert!(error.contains(&path.display().to_string()), "{error}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
    }

    /// The refusal comes before any sign-in step: no browser, no network, no prompt
    #[tokio::test]
    async fn signing_in_with_a_config_that_does_not_load_stops_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let broken = "[download\ntarget_directory = \"/data\"\n";
        std::fs::write(&path, broken).unwrap();

        for provider in [None, Some("real-debrid".to_string())] {
            let error = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                execute_login(false, true, provider, false, Some(path.clone())),
            )
            .await
            .expect("the sign-in went on instead of stopping")
            .unwrap_err()
            .to_string();
            assert!(error.contains(&path.display().to_string()), "{error}");
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
    }

    #[test]
    fn no_config_or_an_empty_one_starts_from_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        assert!(load_or_create_config(&path).unwrap().auth.is_none());

        std::fs::write(&path, "").unwrap();
        assert!(load_or_create_config(&path).unwrap().auth.is_none());
    }

    struct Pasted(Option<&'static str>);

    impl TokenSource for Pasted {
        fn token(&mut self, _prompt: &str) -> Result<Option<String>> {
            Ok(self.0.map(str::to_string))
        }
    }

    fn real_debrid_config(dir: &tempfile::TempDir) -> PathBuf {
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[provider]\nname = \"real-debrid\"\n").unwrap();
        path
    }

    #[tokio::test]
    async fn a_pasted_real_debrid_token_is_checked_and_saved() {
        let mut server = mockito::Server::new_async().await;
        let user = server
            .mock("GET", "/user")
            .match_header("authorization", "Bearer SECRET-rd-token")
            .with_status(200)
            .with_body(r#"{"id": 42, "username": "someone", "type": "premium"}"#)
            .expect(1)
            .create_async()
            .await;
        let dir = tempfile::tempdir().unwrap();
        let path = real_debrid_config(&dir);

        // Spaces and the line end of a paste are dropped
        let mut pasted = Pasted(Some("  SECRET-rd-token\n"));
        real_debrid_login(
            false,
            Some(path.clone()),
            &mut pasted,
            Some(&server.url()),
            SaveAs::Default,
        )
        .await
        .unwrap();

        user.assert_async().await;
        let saved = Config::load(&path).unwrap();
        assert_eq!(saved.provider.name, "real-debrid");
        assert_eq!(
            saved.auth.and_then(|a| a.token).as_deref(),
            Some("SECRET-rd-token")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    /// A config written by hand: comments, a `~` path, a setting left at its default by
    /// not being there, and a key this version does not know
    const BY_HAND: &str = "\
# My NAS. Do not touch the folder below.
[download]
target_directory = \"~/media/incoming\"  # on the big disk
workers = 3

[provider]
name = \"real-debrid\"

[future]
setting_from_a_newer_version = true
";

    /// What signing in must leave exactly as it was written
    fn kept(saved: &str) {
        for line in [
            "# My NAS. Do not touch the folder below.",
            "target_directory = \"~/media/incoming\"  # on the big disk",
            "workers = 3",
            "[future]",
            "setting_from_a_newer_version = true",
        ] {
            assert!(saved.contains(line), "lost {line:?} from:\n{saved}");
        }
        // Nothing the file did not set is written out as a default
        assert!(!saved.contains("[logging]"), "{saved}");
        assert!(!saved.contains("max_retries"), "{saved}");
    }

    #[tokio::test]
    async fn a_pasted_token_changes_only_the_sign_in_in_a_config_written_by_hand() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/user")
            .with_body(r#"{"id": 42, "username": "someone", "type": "premium"}"#)
            .create_async()
            .await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, BY_HAND).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        }

        real_debrid_login(
            false,
            Some(path.clone()),
            &mut Pasted(Some("SECRET-rd-token")),
            Some(&server.url()),
            SaveAs::Default,
        )
        .await
        .unwrap();

        let saved = std::fs::read_to_string(&path).unwrap();
        kept(&saved);
        let config = Config::load(&path).unwrap();
        assert_eq!(config.provider.name, "real-debrid");
        assert_eq!(
            config.auth.and_then(|a| a.token).as_deref(),
            Some("SECRET-rd-token")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "others can read the token");
        }
    }

    #[test]
    fn a_putio_token_changes_only_the_sign_in_in_a_config_written_by_hand() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");

        // As the default provider: `[auth]`
        let putio = BY_HAND.replace("real-debrid", "putio");
        std::fs::write(&path, &putio).unwrap();
        save_putio_token(&path, "SECRET-putio-token".to_string(), false).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        kept(&saved);
        let config = Config::load(&path).unwrap();
        assert_eq!(
            config.auth.and_then(|a| a.token).as_deref(),
            Some("SECRET-putio-token")
        );

        // Beside Real-Debrid: its own section, and Real-Debrid stays the default
        std::fs::write(&path, BY_HAND).unwrap();
        save_putio_token(&path, "SECRET-putio-token".to_string(), true).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        kept(&saved);
        let config = Config::load(&path).unwrap();
        assert_eq!(config.provider.name, "real-debrid");
        assert!(config.auth.is_none());
        let section = &config.providers["putio"];
        assert!(section.enabled);
        assert_eq!(section.token.as_deref(), Some("SECRET-putio-token"));
    }

    /// What an earlier sign-in left in the file goes when a token replaces it: a
    /// password must not stay behind, nor what renewed a device sign-in
    #[tokio::test]
    async fn a_token_replaces_an_older_sign_in_and_leaves_nothing_of_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");

        // Put.io: a username and app password, replaced by a token
        std::fs::write(
            &path,
            "# kept\n[auth]\nauth_method = \"AppPassword\"\nusername = \"someone\"\n\
             password = \"SECRET-old-password\"\n\n[download]\nworkers = 3 # kept too\n",
        )
        .unwrap();
        save_putio_token(&path, "SECRET-putio-token".to_string(), false).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("SECRET-old-password"), "{saved}");
        assert!(!saved.contains("username"), "{saved}");
        assert!(saved.contains("# kept\n"), "{saved}");
        assert!(saved.contains("workers = 3 # kept too"), "{saved}");
        let config = Config::load(&path).unwrap();
        config.validate().unwrap();
        let auth = config.auth.unwrap();
        assert_eq!(auth.auth_method, putio_sync_core::config::AuthMethod::Token);
        assert_eq!(auth.token.as_deref(), Some("SECRET-putio-token"));

        // The same with `[auth]` written on one line
        std::fs::write(
            &path,
            "auth = { auth_method = \"AppPassword\", username = \"someone\", \
             password = \"SECRET-old-password\" }\n",
        )
        .unwrap();
        save_putio_token(&path, "SECRET-putio-token".to_string(), false).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("SECRET-old-password"), "{saved}");
        let auth = Config::load(&path).unwrap().auth.unwrap();
        assert_eq!(auth.token.as_deref(), Some("SECRET-putio-token"));

        // Real-Debrid: a device sign-in, replaced by a pasted token
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/user")
            .with_body(r#"{"id": 42, "username": "someone", "type": "premium"}"#)
            .create_async()
            .await;
        let device = format!(
            "{BY_HAND}\n[auth]\ntoken = \"SECRET-old-access\"\n\n[providers.real-debrid]\n\
             client_id = \"made-id\"\nclient_secret = \"SECRET-made-secret\"\n\
             refresh_token = \"SECRET-refresh\"\ntoken_expires_at = 1900000000\n"
        );
        std::fs::write(&path, device).unwrap();
        real_debrid_login(
            false,
            Some(path.clone()),
            &mut Pasted(Some("SECRET-rd-token")),
            Some(&server.url()),
            SaveAs::Default,
        )
        .await
        .unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        kept(&saved);
        for gone in [
            "SECRET-old-access",
            "SECRET-made-secret",
            "SECRET-refresh",
            "made-id",
            "token_expires_at",
        ] {
            assert!(!saved.contains(gone), "{gone} stayed in:\n{saved}");
        }
        let config = Config::load(&path).unwrap();
        assert_eq!(
            config.auth.and_then(|a| a.token).as_deref(),
            Some("SECRET-rd-token")
        );
    }

    /// A device sign-in in a config written by hand that names no provider: Real-Debrid
    /// becomes the provider, and the rest stays
    #[tokio::test]
    async fn a_device_sign_in_changes_only_the_sign_in_in_a_config_written_by_hand() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/oauth/v2/device/code")
            .match_query(mockito::Matcher::Any)
            .with_body(r#"{"device_code":"DEV","user_code":"ABCD","interval":5,"expires_in":600,"verification_url":"https://real-debrid.com/device"}"#)
            .create_async()
            .await;
        server
            .mock("GET", "/oauth/v2/device/credentials")
            .match_query(mockito::Matcher::Any)
            .with_body(r#"{"client_id":"made-id","client_secret":"made-secret"}"#)
            .create_async()
            .await;
        server
            .mock("POST", "/oauth/v2/token")
            .with_body(r#"{"access_token":"ACCESS","expires_in":3600,"token_type":"Bearer","refresh_token":"REFRESH"}"#)
            .create_async()
            .await;
        server
            .mock("GET", "/user")
            .with_body(r#"{"id": 42, "username": "someone", "type": "premium"}"#)
            .create_async()
            .await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let no_provider = BY_HAND.replace("[provider]\nname = \"real-debrid\"\n\n", "");
        assert!(!no_provider.contains("[provider]"));
        std::fs::write(&path, no_provider).unwrap();

        real_debrid_device_login(
            false,
            Some(path.clone()),
            Some(&server.url()),
            SaveAs::Default,
            Some(std::time::Duration::from_millis(1)),
        )
        .await
        .unwrap();

        let saved = std::fs::read_to_string(&path).unwrap();
        kept(&saved);
        let config = Config::load(&path).unwrap();
        config.validate().unwrap();
        assert_eq!(config.provider.name, "real-debrid");
        assert_eq!(config.auth.and_then(|a| a.token).as_deref(), Some("ACCESS"));
        let section = &config.providers["real-debrid"];
        assert_eq!(section.refresh_token.as_deref(), Some("REFRESH"));
        assert_eq!(section.client_secret.as_deref(), Some("made-secret"));
    }

    #[test]
    fn a_first_sign_in_writes_a_new_private_config() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new").join("config.toml");
        save_putio_token(&path, "SECRET-putio-token".to_string(), false).unwrap();
        let config = Config::load(&path).unwrap();
        assert_eq!(
            config.auth.and_then(|a| a.token).as_deref(),
            Some("SECRET-putio-token")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[tokio::test]
    async fn a_token_for_a_second_provider_is_saved_beside_the_default() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/user")
            .match_header("authorization", "Bearer SECRET-rd-token")
            .with_body(r#"{"id": 42, "username": "someone", "type": "premium"}"#)
            .create_async()
            .await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[auth]\nauth_method = \"Token\"\ntoken = \"putio-token\"\n",
        )
        .unwrap();

        real_debrid_login(
            false,
            Some(path.clone()),
            &mut Pasted(Some("SECRET-rd-token")),
            Some(&server.url()),
            SaveAs::Beside,
        )
        .await
        .unwrap();

        // Put.io stays the default, signed in as it was
        let saved = Config::load(&path).unwrap();
        saved.validate().unwrap();
        assert_eq!(saved.provider.name, "putio");
        assert_eq!(
            saved.auth.and_then(|a| a.token).as_deref(),
            Some("putio-token")
        );
        let section = &saved.providers["real-debrid"];
        assert!(section.enabled);
        assert_eq!(section.token.as_deref(), Some("SECRET-rd-token"));
    }

    #[tokio::test]
    async fn a_device_sign_in_waits_for_the_code_and_saves_what_renews_the_token() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/oauth/v2/device/code")
            .match_query(mockito::Matcher::Any)
            .with_body(r#"{"device_code":"DEV","user_code":"ABCD","interval":5,"expires_in":600,"verification_url":"https://real-debrid.com/device"}"#)
            .create_async()
            .await;
        server
            .mock("GET", "/oauth/v2/device/credentials")
            .match_query(mockito::Matcher::Any)
            .with_body(r#"{"client_id":"made-id","client_secret":"made-secret"}"#)
            .create_async()
            .await;
        server
            .mock("POST", "/oauth/v2/token")
            .with_body(r#"{"access_token":"ACCESS","expires_in":3600,"token_type":"Bearer","refresh_token":"REFRESH"}"#)
            .create_async()
            .await;
        server
            .mock("GET", "/user")
            .match_header("authorization", "Bearer ACCESS")
            .with_body(r#"{"id": 42, "username": "someone", "type": "premium"}"#)
            .create_async()
            .await;
        let dir = tempfile::tempdir().unwrap();
        let every = Some(std::time::Duration::from_millis(1));

        // Beside Put.io
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[auth]\ntoken = \"putio-token\"\n").unwrap();
        let url = server.url();
        real_debrid_device_login(false, Some(path.clone()), Some(&url), SaveAs::Beside, every)
            .await
            .unwrap();
        let saved = Config::load(&path).unwrap();
        saved.validate().unwrap();
        assert_eq!(
            saved.auth.as_ref().and_then(|a| a.token.as_deref()),
            Some("putio-token")
        );
        let section = &saved.providers["real-debrid"];
        assert!(section.enabled);
        assert_eq!(section.token.as_deref(), Some("ACCESS"));
        assert_eq!(section.client_id.as_deref(), Some("made-id"));
        assert_eq!(section.client_secret.as_deref(), Some("made-secret"));
        assert_eq!(section.refresh_token.as_deref(), Some("REFRESH"));
        assert!(section.token_expires_at.unwrap() > 0);

        // As the default provider: the token is `[auth]`'s
        let path = real_debrid_config(&dir);
        real_debrid_device_login(
            false,
            Some(path.clone()),
            Some(&url),
            SaveAs::Default,
            every,
        )
        .await
        .unwrap();
        let saved = Config::load(&path).unwrap();
        saved.validate().unwrap();
        assert_eq!(saved.auth.and_then(|a| a.token).as_deref(), Some("ACCESS"));
        let section = &saved.providers["real-debrid"];
        assert_eq!(section.token, None);
        assert_eq!(section.refresh_token.as_deref(), Some("REFRESH"));

        // A pasted token afterwards drops what renewed the old one
        real_debrid_login(
            false,
            Some(path.clone()),
            &mut Pasted(Some("ACCESS")),
            Some(&url),
            SaveAs::Default,
        )
        .await
        .unwrap();
        let saved = Config::load(&path).unwrap();
        assert_eq!(saved.providers["real-debrid"].refresh_token, None);
    }

    #[tokio::test]
    async fn a_first_real_debrid_login_makes_it_the_installs_provider() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/user")
            .with_body(r#"{"id": 42, "username": "someone", "type": "premium"}"#)
            .create_async()
            .await;
        let dir = tempfile::tempdir().unwrap();
        // No config file yet
        let path = dir.path().join("config.toml");
        real_debrid_login(
            false,
            Some(path.clone()),
            &mut Pasted(Some("rd-token")),
            Some(&server.url()),
            SaveAs::Default,
        )
        .await
        .unwrap();
        let saved = Config::load(&path).unwrap();
        assert_eq!(saved.provider.name, putio_sync_client::realdebrid::NAME);
        assert_eq!(
            saved.auth.and_then(|a| a.token).as_deref(),
            Some("rd-token")
        );
        assert!(saved
            .providers
            .get("real-debrid")
            .and_then(|s| s.token.clone())
            .is_none());
    }

    #[tokio::test]
    async fn a_refused_or_missing_real_debrid_token_is_not_saved() {
        let mut server = mockito::Server::new_async().await;
        let user = server
            .mock("GET", "/user")
            .with_status(401)
            .with_body(r#"{"error": "bad_token", "error_code": 8}"#)
            .expect(1)
            .create_async()
            .await;
        let dir = tempfile::tempdir().unwrap();
        let path = real_debrid_config(&dir);
        let before = std::fs::read_to_string(&path).unwrap();

        let err = real_debrid_login(
            false,
            Some(path.clone()),
            &mut Pasted(Some("SECRET-rd-token")),
            Some(&server.url()),
            SaveAs::Default,
        )
        .await
        .unwrap_err();
        assert!(!format!("{err:#}").contains("SECRET-rd-token"));
        // Nothing pasted: no call at all
        for nothing in [None, Some("  \n")] {
            real_debrid_login(
                false,
                Some(path.clone()),
                &mut Pasted(nothing),
                Some(&server.url()),
                SaveAs::Default,
            )
            .await
            .unwrap_err();
        }
        user.assert_async().await;
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    }

    #[tokio::test]
    async fn no_save_checks_the_real_debrid_token_and_writes_nothing() {
        let mut server = mockito::Server::new_async().await;
        server
            .mock("GET", "/user")
            .with_status(200)
            .with_body(r#"{"id": 42, "username": "someone", "type": "premium"}"#)
            .create_async()
            .await;
        let dir = tempfile::tempdir().unwrap();
        let path = real_debrid_config(&dir);
        let before = std::fs::read_to_string(&path).unwrap();

        real_debrid_login(
            true,
            Some(path.clone()),
            &mut Pasted(Some("SECRET-rd-token")),
            Some(&server.url()),
            SaveAs::Default,
        )
        .await
        .unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    }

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
