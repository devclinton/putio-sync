## Sign-in options

The API token always works. Besides it, Settings › Sign-in (or `[sign_in]` in the
config) turns on:

- **A username and password.** The sign-in page takes them, and so does HTTP basic auth
  (`curl -u admin:… http://nas:15432/status`). Passwords are stored as argon2id hashes;
  a new password ends the sessions signed in with the old one.
- **Google, GitHub or Discord.** Register an OAuth app with the provider, give it the
  redirect URL Settings shows (`<address>/auth/oauth/<provider>/callback`), and enter its
  client ID and secret. Only accounts on the provider's allow-list get in: an account
  name (GitHub login, Discord username) or a verified email. The doctor reports a
  provider that is on without a client ID, secret or allow-list.

Behind a reverse proxy, set `public_url` (or have the proxy send `X-Forwarded-Proto` and
`X-Forwarded-Host`) so redirect URLs and the Secure cookie flag are right. A browser that
signs in gets an HttpOnly, SameSite=Strict cookie for `session_hours` (default 168);
writes made with it also need the `X-CSRF-Token` the UI reads from `/auth/status`.
Failed sign-ins count toward the same lockout as wrong tokens. **Sign out everywhere**
ends every session. Radarr, Sonarr and the Transmission API keep using the token.

### Host names (DNS rebinding)

The API answers only to host names a person really uses: IP addresses, `localhost`, names
with no dot (`nas:15432`), `*.local`, `*.lan`, `*.home`, `*.home.arpa`, `*.internal`, `*.ts.net`, the host of `[sign_in] public_url`, and
the names in `[api] allowed_hosts`. A request for any other name gets `421 Misdirected
Request` with a message naming the setting. This stops a web page from pointing its own
name at the server and using your browser's access (DNS rebinding). If you reach the UI
through a reverse proxy that passes the original `Host` on, set `public_url` or add the
name:

```toml
[api]
allowed_hosts = ["sync.example.org", "*.lan.example.org"]
```

Responses carry `Cache-Control: no-store` (the UI's own files aside),
`Cross-Origin-Opener-Policy`, `Permissions-Policy`, and, when `public_url` is `https://`,
`Strict-Transport-Security`. Password checks run two at a time, and a burst of wrong
passwords is counted before it is checked, so it can't use up the server's memory; the
Transmission API for Radarr and Sonarr has its own failure counter, so a wrong password
there can't lock the UI out. The setup code (setup mode) works for an hour, then a new one
is printed on the console.

## Tailscale

putio-sync reads Tailscale's state from tailscaled's socket
(`/var/run/tailscale/tailscaled.sock`, or `[tailscale] socket`, or
`PUTIO_SYNC_TAILSCALE_SOCKET`), or from the `tailscale` CLI when there is no socket. It
never changes your Tailscale setup. Settings › Network and access › Tailscale shows the state, the MagicDNS
name, the tailnet addresses, the addresses that open putio-sync over the tailnet, and
hints when something is missing; the mobile app and scripts get the same from
`GET /tailscale`. The doctor's Tailscale check warns when a Tailscale feature is on but
Tailscale can't serve it.

```toml
[tailscale]
identity_sign_in = true                # off by default
allowed_users = ["alice@example.com"]  # empty lets nobody in
tailnet_only = false                   # daemon only; applies when saved
```

### Sign in with Tailscale

With `identity_sign_in` on, allowed users open the UI and the API without the token:

- **Through `tailscale serve`** (`tailscale serve --bg 15432`, which gives an
  `https://<name>.<tailnet>.ts.net` address). serve adds `Tailscale-User-Login` and
  `Tailscale-User-Name` to each request; putio-sync trusts them **only on a loopback
  connection**, so anyone else on the LAN can't send them, **and only while tailscaled's
  serve config proxies to the port the request came in on**. Another proxy on the same
  machine, or a port `tailscale serve` doesn't front, gets no identity. Don't run another
  proxy to the same port as serve: it could pass the header on.
- **Straight over the tailnet**, to `http://<name>:15432`: putio-sync asks tailscaled who
  the peer address belongs to.

Tagged devices (no user) are refused, and **Funnel** requests never sign in this way: on
the public internet the token is needed. Everybody else still needs the token, which
always works. Sign-ins and refusals are counted in `putio_sync_tailscale_identity_total`.

### Listen on the tailnet only

`tailnet_only` makes `daemon` and `server` listen on the node's tailnet IPv4 address
instead of `[api] bind`, so the LAN can't reach the API: it is the same as
`bind = "tailnet:<port>"` for each port in `[api] bind`, and a list can mix `tailnet:`
with other entries (see [Listen addresses](web-ui.md#listen-addresses)). If Tailscale isn't up
when putio-sync starts, it keeps asking (every second for 5 minutes, then every 30
seconds); it never falls back to another address. Saving it from Settings is refused when
Tailscale has no address to give. Under `daemon`, turning it on or off moves the API at
once. `server --bind` replaces it.
With userspace networking (common in containers) there is no tailnet address to listen
on: use `tailscale serve` instead.

### Docker, sidecars and Unraid

- **Tailscale on the host**: mount its socket,
  `-v /var/run/tailscale:/var/run/tailscale`.
- **Tailscale in a sidecar container**: put the sidecar's socket on a volume shared
  with putio-sync (for example at `/var/run/tailscale`, with
  `TS_SOCKET=/var/run/tailscale/tailscaled.sock` on the sidecar), and run putio-sync in
  the sidecar's network (`network_mode: service:tailscale`) so serve and tailnet
  connections reach it.
- **Unraid**: Unraid's Tailscale plugin runs tailscaled on the host; mount
  `/var/run/tailscale` into the container as above.
- **Bridge networking caveat**: when serve runs on the host and putio-sync in a
  bridge-network container, serve's requests arrive from the bridge gateway (such as
  `172.17.0.1`), not loopback, so its identity headers are ignored. Use host
  networking, the sidecar layout, or the token.
