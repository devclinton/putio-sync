//! Starts the API and web UI listener on the daemon's own engine (feature 004, R4).
//!
//! It listens on [`Config::api_listen`] through the API crate's supervisor (feature
//! 037): every listed address, interface and tailnet entries followed as their addresses
//! change. With `[tailscale] tailnet_only` (feature 036) the list is the tailnet address
//! on each port. An entry with no address waits; nothing falls back to another address.
//!
//! [`ApiListener::apply`] follows a published config (hot reload, part 3): a new
//! `[api] bind` or `[tailscale] tailnet_only` moves the listener without a restart.
//! `[api] listen` itself is read only at startup.

use putio_sync_api::listen::{Bound, ListenerHandle, Supervisor};
use putio_sync_api::{router, spawn_arr_refresh, AppState};
use putio_sync_core::config::Config;
use putio_sync_core::error::CoreError;
use std::time::Duration;
use tracing::{info, warn};

/// How long `start` waits for a first address before returning
const FIRST_BIND: Duration = Duration::from_secs(2);

/// Below this the token is worth warning about: the right token gets in even while its
/// IP is rate limited, so a short one can be guessed. Setup makes 43 characters
const SHORT_TOKEN: usize = 24;

fn short_token(token: &str) -> bool {
    token.chars().count() < SHORT_TOKEN
}

/// The running API listener
pub struct ApiListener {
    handle: ListenerHandle,
}

impl ApiListener {
    /// What it holds now
    pub fn bound(&self) -> Bound {
        self.handle.bound.clone()
    }

    /// Listen where `config` says: its `[api] bind` (or `PUTIO_SYNC_API_BIND`) with
    /// `tailnet_only` applied. An invalid list is logged and changes nothing.
    pub fn apply(&self, config: &Config) {
        match config.api_listen() {
            Ok(entries) => {
                let shown: Vec<String> = entries.iter().map(ToString::to_string).collect();
                if self.handle.set_entries(entries) {
                    info!(
                        bind = %shown.join(", "),
                        tailnet_only = config.tailscale.tailnet_only,
                        "API addresses changed"
                    );
                }
            }
            Err(e) => warn!(error = %e, "API addresses not applied"),
        }
    }
}

/// Start the listener for `state` when `[api] listen` is on.
///
/// The resolved token (env override applied) is written into the state's config, so
/// the auth middleware sees it. Returns the listener (its addresses filled in the
/// background), or `None` when `[api] listen` is off. A bind failure is logged and
/// retried, and the daemon carries on (FR-004); an invalid setting is an error.
pub async fn start(config: &Config, state: AppState) -> Result<Option<ApiListener>, CoreError> {
    let resolved = config.resolve_api()?;
    let settings = resolved.value;
    let source = resolved.source;

    if !settings.listen {
        info!(source = ?source, "API listener disabled");
        return Ok(None);
    }

    let token_set = settings.token.is_some();
    match settings.token.as_deref() {
        None => warn!("API token not configured (set [api] auth_token or PUTIO_SYNC_API_TOKEN); all API and UI requests will be refused"),
        Some(token) if short_token(token) => warn!(
            min_length = SHORT_TOKEN,
            "API token is short and could be guessed; use a random value of at least 24 characters (`openssl rand -base64 32`)"
        ),
        Some(_) => {}
    }
    state.config.write().await.api.auth_token = settings.token;

    let entries = config.api_listen()?;
    let shown: Vec<String> = entries.iter().map(ToString::to_string).collect();
    let bound = Bound::default();
    let state = state.with_listening(bound.clone());
    let handle = Supervisor::spawn(
        "API",
        entries,
        state.tailscale.clone(),
        router(state.clone()),
        bound.clone(),
    );
    handle.first_bound(FIRST_BIND).await;
    // After the first bind, so Radarr/Sonarr hear the port actually listened on
    spawn_arr_refresh(&state).await;
    putio_sync_api::spawn_usage_stats(&state);
    info!(
        bind = %shown.join(", "),
        tailnet_only = config.tailscale.tailnet_only,
        token = if token_set { "set" } else { "unset" },
        source = ?source,
        "API listener enabled"
    );
    Ok(Some(ApiListener { handle }))
}

// The fake tailscaled listens on a unix socket
#[cfg(all(test, unix))]
mod tests {
    use putio_sync_api::listen::{resolve_all, Bound, Gives, Schedule, Supervisor};
    use putio_sync_core::listen::ListenAddr;
    use putio_sync_tailscale::{Cli, TailscaleService};
    use std::net::SocketAddr;
    use std::sync::Arc;
    use std::time::Duration;

    /// A fake tailscaled on `socket` that answers Running with 100.101.102.103
    fn fake_tailscaled(socket: std::path::PathBuf, after: Duration) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        tokio::spawn(async move {
            tokio::time::sleep(after).await;
            let listener = tokio::net::UnixListener::bind(&socket).unwrap();
            while let Ok((mut conn, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                let _ = conn.read(&mut buf).await;
                let body =
                    r#"{"BackendState":"Running","TUN":true,"TailscaleIPs":["100.101.102.103"]}"#;
                let _ = conn
                    .write_all(format!("HTTP/1.0 200 OK\r\n\r\n{body}").as_bytes())
                    .await;
            }
        });
    }

    #[tokio::test]
    async fn tailnet_waits_then_gives_the_tailnet_address() {
        let dir = short_dir();
        let socket = dir.path().join("tailscaled.sock");
        let tailscale =
            TailscaleService::new(&socket, Cli::Off).with_timeout(Duration::from_millis(200));
        let entries = [ListenAddr::Tailnet { port: 15432 }];
        match &resolve_all(&entries, &tailscale).await[0] {
            Gives::Waiting(why) => assert!(why.contains("isn't on"), "{why}"),
            other => panic!("expected waiting, got {other:?}"),
        }
        fake_tailscaled(socket, Duration::ZERO);
        let mut got = None;
        for _ in 0..100 {
            if let Gives::Addrs(a) = &resolve_all(&entries, &tailscale).await[0] {
                got = Some(a.clone());
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(
            got.unwrap(),
            vec![SocketAddr::from(([100, 101, 102, 103], 15432))]
        );
    }

    #[tokio::test]
    async fn waiting_tailnet_never_falls_back() {
        let dir = short_dir();
        let tailscale = Arc::new(
            TailscaleService::new(dir.path().join("none.sock"), Cli::Off)
                .with_timeout(Duration::from_millis(100)),
        );
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let resolver: putio_sync_api::listen::Resolver = Arc::new(move |entries| {
            let tailscale = tailscale.clone();
            Box::pin(async move { resolve_all(&entries, &tailscale).await })
        });
        let h = Supervisor::spawn_with(
            "API",
            vec![ListenAddr::Tailnet { port }],
            resolver,
            axum::Router::new(),
            Bound::default(),
            Schedule {
                fast: Duration::from_millis(20),
                fast_for: Duration::from_millis(100),
                slow: Duration::from_millis(20),
            },
        );
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(h.bound.get().is_empty());
        // Nothing took the port on any address
        assert!(std::net::TcpListener::bind(("0.0.0.0", port)).is_ok());
        h.stop(Duration::from_millis(100)).await;
    }

    /// A temp dir under /tmp: unix socket paths must stay under about 104 bytes, which a
    /// long `TMPDIR` breaks
    fn short_dir() -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix("ts")
            .tempdir_in("/tmp")
            .unwrap()
    }
}

#[cfg(test)]
mod token_tests {
    use super::short_token;

    #[test]
    fn tokens_under_24_characters_are_short() {
        assert!(short_token("t0k"));
        assert!(short_token(&"a".repeat(23)));
        assert!(!short_token(&"a".repeat(24)));
        // What setup generates: 32 random bytes as base64url
        assert!(!short_token("q7Zp0x1cY9mJv4bTnQe2Wr8sKdLhFgAuIoPzXyCv3Ns"));
    }
}
