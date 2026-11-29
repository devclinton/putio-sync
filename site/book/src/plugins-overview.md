## Plugins

Plugins are small Lua scripts that run inside putio-sync on the same events as hooks,
with no other program to install. Seven come with it, all off until turned on. Four are
**ntfy**, **Discord**, **Telegram** and **Pushover** notifications, which group repeats so a busy
night sends a summary instead of a hundred messages. Settings › Plugins lists the ones that
are off, one line each with **Enable**, and gives each one that is on a tab of its own that
edits its settings, shows the hosts it contacts and sends a test event. Settings ›
**Notifications** shows email and the four notifiers on one page: each one's state, its
events and a test button.

Email is built in rather than a plugin: `[notifications.smtp]` (see `config.example.toml`)
sends the chosen events as plain text over STARTTLS, TLS or, for a relay on the LAN, no
encryption and no login, and groups repeats the same way. It runs under `daemon`;
`server` keeps the settings and sends only the test email.

**Plex**, **Jellyfin** and **Emby** plugins rescan just the folder of each finished
download, so new episodes show up within seconds. Files landing in the same folder are
grouped into one rescan, and under the daemon an item is rescanned once, when its pipeline
has finished (subtitles and translations included). Plex signs in with a code at plex.tv/link (no token to paste),
both pickers load from the server, and path rules cover a server that sees the downloads
under another path. The doctor checks the server, the token and the path rules.

```toml
[[plugins]]
name = "ntfy"
enabled = true
approved_hosts = ["ntfy.sh"]   # written by Settings when you save

[plugins.config]
topic = "my-nas-8f3k"
```

Your own plugins go in a folder per plugin under `plugins_dir` (default `plugins` next to
the config file), each with a `plugin.toml` and a `main.lua`, or a `plugin.wasm` built
from Rust, Go or another language; **Install a plugin** in Settings takes a URL or the
files. They run sandboxed: no programs or sockets, a time limit per call (default 10 s)
and a memory limit (default 32 MiB). They can only reach the HTTP hosts and folders they
declare and you approve, and they can keep a small key-value store. A slow or failing plugin never holds up a sync.
Secret settings are masked everywhere and never logged. See [PLUGINS.md](../../../PLUGINS.md) for
the manifest, the `putio` API and the limits.

**More plugins** in Settings › Plugins installs reviewed plugins by other people from the
[plugin registry](https://github.com/devclinton/putio-sync-plugin-registry). To list your
own, see its [CONTRIBUTING.md](https://github.com/devclinton/putio-sync-plugin-registry/blob/main/CONTRIBUTING.md).
