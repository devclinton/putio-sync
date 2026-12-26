## Web UI

`daemon` serves a browser UI and the JSON API on one port, by default
`http://<nas>:15432/` (for example `http://192.168.1.50:15432/`). It works on a phone
as well as a desktop.

![The Status page: sync state, queue counts, a Put.io storage warning and the active transfers](../../../site/screenshots/status-desktop-light.png)

The pages:

- **Status**: version, uptime, last and next sync, queue counts, active downloads,
  workers, watch folders, disk space and Put.io reachability. **Sync now** starts a
  folder sync at once; a second click while one runs says it is already in progress.
  While the [download folder guard](configuration.md#download-folder-guard) holds the
  queue, the headline says why, with the fix, **Check now** and, for a folder with no
  marker file, **Use this folder**.
- **Active**: every transfer on its way to local storage, once each, in its Put.io or Local stage,
  with pause, resume and a Recently finished list ([details](sync-and-watch.md#active-transfers)).
- **Queue**: pause, resume, skip, reorder (up, down, first, last), clear completed,
  cancel a running download. Higher priority downloads first; a move renumbers the
  whole queue. The **Pause local downloads** switch stops all local downloads at once.
- **Put.io**: browse folders, filter by name, queue a file or a whole folder
  ("found, queued, skipped, blocked"), delete from Put.io with confirmation. Delete is
  refused for files that are queued, downloading or paused. Tick rows (or **Select
  all**) to download or delete several at once, with one confirmation for the lot;
  queued files can't be ticked.
- **Transfers**: add a magnet link, URL or `.torrent` file; retry a failed transfer;
  remove a transfer (Put.io cancels it). Put.io has no pause or resume for transfers.
  A transfer still downloading with no new bytes for 6 hours gets a **stalled** badge
  and the likely reason (availability below 100%, no peers, or no progress); see
  [Stalled transfers](sync-and-watch.md#stalled-transfers). **Copy magnet** copies its magnet link,
  and **Re-add** cancels it and adds the same magnet again to the same folder.
  Tick rows (or **Select all**) to retry or remove several at once. **Clear
  completed** (completed and seeding), **Clear failed** and **Clear all finished**
  remove those transfers from the Put.io transfer list after a confirm with the count;
  their files stay in the account.
- **History**: downloads and deletions, filtered by action and by name, with how each
  download was verified; the Verification panel runs **Verify everything**.
- **Stats**: charts of what was downloaded and when (see [Stats page](#stats-page)).
- **Doctor**: the latest health report with **Run now** and one-click fixes; a fix that
  deletes lists what it will touch and asks first (see [Doctor](commands.md#doctor)).
- **Settings**: download, watcher, logging and notification settings (see
  [Settings from the UI](#settings-from-the-ui)). The API token and Put.io
  credentials are never shown.

The UI is built into the binary and the Docker image; there is nothing else to install
or mount.

### Guides

The docs have a [Guides](https://devclinton.github.io/putio-sync/docs/guides/index.html)
part: setup for each platform, adding Radarr, folder rules or metrics to a running setup,
and switching from another download client. The web UI links to them where you need them: a
**Setup guide** link in the setup wizard (for your install: Unraid, TrueNAS, Docker, and so
on), a **Guide** link on the Radarr / Sonarr, Folder rules, Torrent watcher and Media server
cards, a **Metrics guide** link on the Network card, and a **Troubleshooting guide** link on
the Doctor and Logs pages.

### Tours and help

The first time you open a page in a browser, a small card says what the page is for in two to
four steps, and outlines the part of the page each step is about. **Next** and **Back** move
through it; **Skip** or Esc closes it; **Don't show tours** turns every tour off. The card has
no backdrop and never blocks the page: you can ignore it and carry on. At phone width it sits
along the bottom, and it does not animate when your system asks for reduced motion. The setup
wizard and the sign-in page have no tour.

Which tours you have seen is saved in the browser only. **Settings › General › Tours and help**
has **Show the tours again**, which brings every tour back and starts the Settings tour.

In Settings, the **?** next to each card heading opens a short explanation of that group of
settings in plain words, with a link to the guide that covers it.

### Command palette

**Cmd+K** (macOS) or **Ctrl+K** opens one search box from any page; on a phone, tap the
magnifier in the top bar. Type to find:

- **Actions**: Sync now, Pause or Resume downloads, Clear completed (asks first), Check for
  updates, Toggle theme and Sign out;
- **Pages** and **Settings**: every page, settings section, card and field, which opens with
  the field in view;
- **Queue**: items in the download queue;
- **Put.io files**: Put.io's own search, opening the folder with the file marked;
- **Local files**: names under the download folder and watch folders, at most 50 hits or
  2 seconds of searching, opening the folder with the file marked;
- **Guides**: the [guides](https://devclinton.github.io/putio-sync/docs/guides/index.html) in
  the docs, found by title or topic ("grafana" finds the metrics guide). Choosing one opens it
  in a new tab. Guides show only once you type something.

Matching is loose, so "subt" finds Subtitles. Arrow keys move, Enter opens, Esc closes.

### Languages

With **Automatic**, the UI uses `[ui] language` from the config file when it is set, then
the browser's language when it has a translation, and English otherwise.
**Settings › General › Language** picks another one for this browser and switches at once.
Translations are machine-made for Arabic, Chinese (simplified and traditional), Danish, Dutch,
Finnish, French, German, Hebrew, Hindi, Indonesian, Italian, Japanese, Korean, Malay,
Norwegian Bokmål, Polish, Portuguese (Brazil and Portugal), Russian, Spanish, Swedish, Thai,
Turkish, Ukrainian and Vietnamese. Names, paths, log lines and messages from the daemon stay as
they are.

The catalogs are `putio-sync-api/ui/i18n/<code>.json`, each mapping the English text to its
translation, so a correction is an edit to one line. After changing UI text, `make i18n`
refreshes `en.json` (`make ci` fails until it is current) and `make i18n-translate` fills the
new strings in every catalog through `atranslate-cli` (set `ATRANSLATE_URL` to the service).

### Stats page

`#/stats` shows, for the last 24 hours, 7, 30 or 90 days, a year or everything:

- totals: files, bytes, time spent downloading and average speed;
- **Bandwidth**: bytes per hour, six hours, day or week, spread over each download's
  duration; hover, tap or use the arrow keys for a bar's details;
- **When**: an hour × weekday heatmap in your local time, by bytes or by files;
- **File types**: video, audio, archive, image, document, subtitle and other, with the
  top extensions in each;
- **Origin**: how each download reached Put.io (a watch folder, added in putio-sync,
  added on Put.io) and its top-level Put.io folder;
- **Sources**: torrent, URL or other; the tracker host; private or public.

Filters for type, source, tracker, privacy, origin, watch folder and Put.io folder sit
above the charts, and clicking a row in a breakdown sets that filter. Filters are kept
in the page address, so a reload or a bookmark keeps them.

The numbers come from putio-sync's own download history, not from Prometheus. Sources
and origins are recorded when a file is queued, starting with this version; older
downloads show as "unknown". Only the tracker's host name is stored, never the tracker
URL or its passkey. Put.io doesn't report DHT peers, so there is no DHT breakdown;
private torrents don't use DHT anyway. The page reads `GET /stats/summary` (token
required), which takes the same filters as query parameters.

### Library check

`#/library` puts Put.io, the download folder and what Radarr and Sonarr asked for side by
side and lists what disagrees. Each row has one fix:

| Section | What it lists | Fix |
|---|---|---|
| On Put.io, not downloaded | A file on Put.io with no download here | **Download** |
| Incomplete on disk | A download that failed or stopped, or a file that is not the size Put.io has | **Queue again** |
| Failing the integrity check | A file that doesn't match Put.io's checksum ([verification](configuration.md#download-verification)) | **Queue again** |
| Downloaded, still on Put.io | Delete after download is on, the file is here in full, and Put.io still has it | **Delete from Put.io** (asks first) |
| Downloaded, gone from Put.io | Delete after download is off and Put.io no longer has the file | none: it can't be downloaded again |
| Waiting for Radarr or Sonarr | Finished over a day ago and still in the download folder, so not imported | a link to the app's queue |

Tick rows and use the section's button to fix several at once (200 at most per click).

What is not listed, on purpose: files that are queued, downloading, paused, held by the
release check, with Radarr or Sonarr, or newer than two sync intervals (they count as
"in progress"); and files a folder rule, a filter, stream mode or a file choice leaves out
(they count as "left out by rules"). A file you moved or renamed after its download is not
reported either.

The page shows the last comparison and its age, and opening it calls nothing. **Refresh**
lists your Put.io files again: one request per folder, four at a time, which takes a few
minutes on a large account. A doctor run makes the same comparison from the listing it
already has, so the page is usually filled in without a refresh. The comparison is kept in
memory: after a restart the page is empty until the first doctor run or refresh. Comparing
changes nothing; only a fix you pick does. Before a fix acts, each row is checked again,
and a Put.io delete happens only when the download is recorded as completed and the local
file is there with the same size.

The last two sections are notes, not warnings. A Put.io file you deleted yourself shows as
"gone from Put.io" while its local copy stays. Radarr and Sonarr keep an item while it
seeds or when "Remove completed" is off, so "waiting" may only mean that. putio-sync does
not ask the apps; it goes by its own record of what it downloaded for them.

`putio-sync doctor --library` prints the same list. The routes are `GET /library`,
`POST /library/refresh` and `POST /library/fix`.

### Token (required)

> **Breaking change.** The API no longer has an open mode. Without a token every request
> except `/health` is refused with 401 `API token not configured`, and the UI shows a
> "set a token and restart" notice instead of the sign-in form.

Set a token in `config.toml` or, preferably, in the environment:

```toml
[api]
auth_token = "a-long-random-string"   # or PUTIO_SYNC_API_TOKEN
```

The token must be non-empty and contain no whitespace; `auth_token = ""` stops
putio-sync at startup. Sign in with it once per browser; the browser keeps it until
you sign out. API clients send
`Authorization: Bearer <token>`. The token is never logged or returned; startup logs
only `token=set` or `token=unset`.

Five wrong tokens from one IP within 60 s lock that IP out until 60 s after its first
failure: further requests get 429 with `Retry-After`. The right token and a signed-in
session still get in, so behind a reverse proxy or `tailscale serve`, where every client
shares one IP, a client with a stale token can't lock you out. Because of that, use a
random token of at least 24 characters (setup makes one); startup warns about a shorter
one. Requests with no token at all are refused but not counted.

> **Plain HTTP.** The UI and API have no TLS. The token crosses the network in clear
> text, so keep the port on a trusted LAN and don't forward it to the internet.

### Settings

| Variable | Setting | Allowed | Default |
|---|---|---|---|
| `PUTIO_SYNC_API_TOKEN` | `api.auth_token` | non-empty, no whitespace | unset (everything refused) |
| `PUTIO_SYNC_API_LISTEN` | `api.listen` | `true`, `false`, `1`, `0` | `true` |
| `PUTIO_SYNC_API_BIND` | `api.bind` | comma-separated addresses (see below) | `0.0.0.0:15432` |

The variable wins over `config.toml`. The variables are read at startup. `listen` is read by
`daemon` only, at startup; `bind` by both `daemon` and `server` (see [Listen addresses](#listen-addresses)).
Under `daemon` a new `[api] bind` in the file or from Settings moves the listener at once,
unless `PUTIO_SYNC_API_BIND` is set.
Set `PUTIO_SYNC_API_LISTEN=0` to turn the listener off. If an address can't be bound,
the daemon logs one `API listener failed to start` error, keeps syncing and tries again. With `[api] enabled = true`
(downloads delegated to a remote API server) the daemon doesn't start its own listener.

Startup lines:

```text
API listener enabled bind=0.0.0.0:15432 token=set source=Config
API token not configured (set [api] auth_token or PUTIO_SYNC_API_TOKEN); all API and UI requests will be refused
```

In Docker, publish the port: `-p 15432:15432`, or add a port mapping for container
port 15432 in the Unraid template.

### Listen addresses

`[api] bind` and `[metrics] bind` take one address or a list:

```toml
[api]
bind = ["127.0.0.1:15432", "eth0:15432", "[::1]:15432", "tailnet:15432"]
```

| Entry | Listens on |
|---|---|
| `0.0.0.0:15432`, `192.168.1.10:15432` | that IPv4 address (`0.0.0.0` = all IPv4 addresses) |
| `[::]:15432`, `[::1]:15432` | that IPv6 address |
| `eth0:15432`, `tailscale0:15432` | every address the interface has, followed as it changes (DHCP, VPN up or down) |
| `tailnet:15432` | this machine's Tailscale IPv4 address, once Tailscale gives one |

An entry with no address now (the interface is down, Tailscale is signed out) waits and
is checked again (every second for 5 minutes, then every 30 seconds); putio-sync never falls back to all
addresses. `PUTIO_SYNC_API_BIND` and `PUTIO_SYNC_METRICS_BIND` take a comma-separated
list. `GET /listen` and Settings › Network and access › Network show each entry and what it listens on now,
and the doctor's "Listening addresses" check warns about an entry with no address.

Under `daemon`, a new list (in `config.toml` or from Settings) applies while it runs: new
addresses are bound first, then the ones no entry gives any more close, so moving to a
free port leaves no gap. An address that can only be bound once an old one closes (the same
port on an overlapping address) is bound right after. Requests already in progress on a
closed address finish. `server` binds its list once, at start.

`server` listens on the same list (tailnet-only included) when no flag is given:

| `server` flags | Listens on |
|---|---|
| none | `[api] bind` (or `tailnet:<port>` with tailnet-only) |
| `--bind H` | `H` with the first configured port; `H` is an IP, an interface or `tailnet` |
| `--bind H --port P` | `H:P` |
| `--port P` | every configured entry, on port `P` |
| `--bind H:P2 --port P` | an error: give the port once |

The Tailscale card and the Radarr/Sonarr host report the port actually listened on.

**Loopback behind a reverse proxy.** With the API on loopback only (`127.0.0.1:15432`)
behind a local reverse proxy (nginx, Caddy), every request arrives from loopback. Keep
`[tailscale] identity_sign_in` off then: putio-sync trusts `tailscale serve`'s identity
headers on a loopback connection, and a proxy could pass them on. The doctor and the
Network settings warn about this combination.

### Settings from the UI

Settings has eight sections: General, Put.io, Downloads, Rules and filters, Integrations,
Plugins, Network and access, and Advanced; the docs name a card as "Settings › Section › Card".
Each section has its own address, `#/settings/<section>`, and `?field=download.verify`
(a config key) opens it at that setting. The search box finds a setting by its label or
help. A section shows *unsaved* while a card in it has unsaved changes, and a count of
its problems (a warning about one of its settings, a card that failed to load, a refused
save); the browser asks before closing the tab with unsaved changes. Rarely changed
fields (buffer and chunk sizes, retry delays, scan intervals and the like) are hidden
until **Show advanced** is on for that section; the choice is kept in this browser.

A save edits only the settings that changed in `config.toml`; comments, blank lines,
ordering and keys it doesn't know stay as they are. The credentials are never written:
`[auth]` and `api.auth_token` stay as they are in the file, so a token set only through
`PUTIO_SYNC_API_TOKEN` never reaches it. The file is replaced atomically and keeps its
mode; a file that doesn't parse is left alone and the save fails. The response
names each changed setting as applying now or needing a restart; the UI shows it as is,
and a save that changed nothing says so. Under `daemon`, the UI and API share the
daemon's download manager and watcher:

| Group | Applies live | Needs a restart |
|---|---|---|
| Logging | `level`, `module_filters`, `buffer_lines`, at once (level and filters are ignored while `RUST_LOG` is set) | `console_format`, `color`, `console_enabled`, `file_*` |
| Download | `workers` (the pool scales), `bandwidth_limit_bytes_per_sec`, `bandwidth_schedule`, `slow_limit_bytes_per_sec`, `windows`, `pause_free_space_mb`, `resume_free_space_mb` (running downloads too), `buffer_size_mb`, `max_retries`, `retry_initial_delay_secs`, `min_free_space_mb`, `on_existing`, `resume_enabled`, `delete_after_download`, `blocked_extensions`, `verify`, `verify_max_redownloads`, `verify_read_limit_mb_per_sec`, `verify_follow_bandwidth_pause`, `layout`, for the next download or verify run; `require_folder_marker` within a second | `target_directory` (new downloads go there at once, but the disk figures stay on the startup folder), and the rest of the group |
| Watcher | everything, at the next scan (also the watcher Start/Stop endpoints); `refresh_cycle` unless `--watch-interval` pins it | — |
| Cleanup | `enabled`, `run_at`, `min_age_hours`, `nested`, from the next run or schedule check | — |
| Release check | — | everything |
| Notifications | `smtp` (email), at once | nothing: the legacy `enabled`, `backend`, `webhook_url`, `email` still parse but are ignored |
| Network | `api_bind`, `metrics_bind`: the listeners move at once (the UI asks first when the new list wouldn't reach the page you're on) | — |
| Tailscale | `identity_sign_in`, `allowed_users`, `socket`, `tailnet_only` (the API moves to the tailnet address, or back), at once | — |
| Event hooks | everything, at once | — |
| Plugins | everything, at once (a new `plugins_dir` is read on save) | — |

Under `server`, the logging rows are the same (when the config file existed at
startup). Download changes reach only the API's own download manager, not the
`--download` background thread, and watcher, notification and network changes need a
restart; `tailnet_only` applies only under `daemon`.
The daily cleanup runs only under `daemon`; under `server`, `min_age_hours` and `nested`
apply to manual runs.

Invalid values are refused with 400 and a JSON `error`, and nothing is saved. A
watch folder must exist before the watcher can be enabled.

### Configuration assistant

Each settings card helps before you save:

- **Preview.** As you edit, the card lists what Save would change, old and new value,
  each marked *applies now* or *needs a restart* for the engine you run (the table
  above), or the reason Save would refuse it. A preview never writes the file.
- **What it affects.** Each field has an *Affects* line saying what it changes.
- **Warnings.** Risky combinations show in the preview, in a banner at the top of
  Settings and in the doctor's *Config file* check:

  | Warning | When |
  |---|---|
  | Danger: only copy in a temporary folder | `delete_after_download` with the download folder in `/tmp`, `/var/tmp` or the system temp folder |
  | Danger: only copy in the container | `delete_after_download` in a container, with the download folder on the container's own disk rather than a mounted volume |
  | Watch folder in the download folder | the watcher on, with a watch folder inside the download folder |
  | Archive in a watch folder | the watcher on, with its archive folder inside a watch folder |
  | Cleanup without a minimum age | the daily cleanup with `min_age_hours = 0` |
  | Many workers | more than 10 download workers |
  | Verbose log file | the log file on with level `trace` or `debug` |

- **Defaults.** The Defaults button fills the card with the default values, keeping
  the download folder; nothing is saved until Save.
- **Backup and restore.** Export downloads `putio-sync-settings.toml` with every
  setting except `[auth]`, `api.auth_token` and `[arr]`. Import (a file or pasted
  text) merges the file over the current settings: keys it leaves out keep their
  value, credentials and `[arr]` in it are ignored and listed, unknown keys are
  listed, and you see the changes before Apply. Apply saves the same way as a card,
  so comments and the file's credentials stay.

### Logs page

`#/logs` shows the most recent log lines the daemon kept in memory: 2,000 by default,
set with `[logging] buffer_lines` (100 to 50,000) or **Settings › Advanced › Logging › Lines kept for
the Logs page**, which applies at once. Only lines the level in effect lets through are
kept, so debug and trace lines appear only while turned on.

- Filter by level (that level and above), module (`putio_sync_download`, a prefix
  matches its submodules) and text. Filters are kept in the page address.
- New lines arrive live. **Pause** holds them with a count; **Resume** shows them. If the
  connection drops, the page reconnects and carries on from the last line it had; lines
  that left memory in the meantime show as skipped.
- **Copy** and **Download** take exactly the lines shown, as text. **Clear view** empties
  the list in this browser only.
- A `file_id` opens the file on Put.io, a `folder_id` or `parent_id` the Put.io page, a
  `transfer_id` the Transfers page, a `hook` or `plugin` Settings and a `run_id` History.
- **Log level** sets the level for everything or for one module, for 30 minutes or until
  restart, and lists what is set with a **Revert** for each. Nothing is written to the
  config file; a config change replaces the base level and keeps these. Each change logs
  one `Log level changed` line. The doctor warns while anything is at debug or trace.

Secrets are masked before a line is kept: configured tokens and passwords, the Put.io app
secret, the notification webhook URL, hook URLs and headers, plugin secrets, any
`token=`/`password=`/`api_key=` style value and `Authorization` or `Bearer` values. URLs
lose their query and user info. The page needs the same sign-in as the rest of the UI.

### What's new

The release notes (`CHANGELOG.md`) are built into the binary. After an upgrade, the first
page you open in the web UI shows a *What's new* panel with the entries the new build
added; *Got it* (or closing it) marks them seen for every browser. The whole changelog is
on the What's new page, linked from the version on the Status page. A new install, and
the first build with this feature, show no panel: everything in that build counts as
seen. Seen entries are kept in the database.

### HTTP API

All routes except `/health`, `/`, `/assets/*`, `/auth/*` and
`/transmission/rpc` (Basic auth, see [Radarr and Sonarr](radarr-and-sonarr.md#radarr-and-sonarr)) need the token,
or one of the [sign-in options](tailscale.md#sign-in-options). Errors are `{"error": "...", "details": "..."}`.

**Anyone with API access can run commands as the app's user.** A command hook, the
`transcription.ffmpeg_path` setting and a plugins folder all make the daemon run programs or
load code, and the settings routes can change them. Treat the API token, a sign-in password and
the Tailscale allow-list as shell access to the machine (in Docker, the container). Saving a
command hook (`PUT /settings/hooks`) or importing a file that adds or changes a hook command, an
ffmpeg path or `plugins_dir` is refused unless the request carries `"confirm_exec": true`; the
web page asks you first. That is a guard against mistakes, not a boundary against someone who
already holds the token.

Two fetches that follow a URL someone else supplies refuse addresses inside the machine: a
plugin installed by URL (public addresses only) and the `.torrent` URL of a Radarr or Sonarr
`torrent-add` (loopback and link-local refused; the private LAN stays open). Cloud metadata
addresses are always refused. Set `PUTIO_SYNC_ALLOW_LOCAL_FETCH=1` to let both reach local
addresses, for a plugin server or an indexer on the same machine.

| Route | Purpose |
|---|---|
| `GET /health` | Liveness, no token |
| `GET /auth/status` | `{"token_configured": true}`, no token. With Tailscale sign-in on, adds `"tailscale_sign_in": true` and, when it lets this request in, `"tailscale": {"login", "name", "via"}` |
| `POST /auth/login` | `{"token": "..."}` → 204, 401 or 429; counted by the lockout |
| `POST /auth/password` | `{"username", "password"}` → 204 with the session cookie, 401, 404 when no password is set, or 429 |
| `POST /auth/logout` | End this browser's session → 204 |
| `GET /auth/oauth/{provider}?return=#/…` | Start a Google, GitHub or Discord sign-in (302 to the provider; 404 when that provider is off). Its `/callback` comes back to the UI |
| `GET`/`PUT /settings/sign-in` | `[sign_in]` with client secrets masked, whether a password is `set`, and each provider's `redirect_url`; the PUT takes `password: {username, new_password, clear}` |
| `POST /settings/sign-in/sign-out-everywhere` | A new session key: every browser signs in again → 204 |
| `GET /status` | Everything on the status page in one response |
| `GET /crash-reports`, `GET /crash-reports/{id}`, `POST /crash-reports/{id}/dismiss` | Crash reports (feature 058): the list with `pending` (undismissed in the last 7 days); one report with its `text`, the prefilled GitHub issue `url`, `search_url` and `truncated`; dismiss one. 404 for an unknown id |
| `GET /whats-new`, `POST /whats-new/seen` | The built-in changelog with each entry marked `new`; record entries as seen (`{"ids": [...]}`) |
| `POST /local/sync` | Start a folder sync now: 202, 409 while one runs, 503 without a database |
| `GET /local/queue`, `/local/queue/stats` | Queue rows and counts. Each row has `waiting`: null, or why it is not downloading as `{"code": "disk_space", "setting": "download.min_free_space_mb", "free_bytes": …, "min_free_bytes": …}` (codes in `specs/066-why-waiting/spec.md`), and `transfer_id` when the file came from a Put.io transfer |
| `POST /local/queue` | `{"file_id": 123}`: queue a file or every file under a folder → 202 with found/queued/skipped/blocked/failed, 404 if unknown |
| `POST /local/queue/{pause,resume}` | Turn the Pause local downloads switch on or off; answers `{"nas_paused": bool}` |
| `POST /local/queue/clear` | Remove completed |
| `GET /active` | The Active pipeline: items by stage and state (each with `waiting`, as on queue rows), counts, `nas_paused` and `recently_finished` |
| `POST /active/{pause,resume}` | `{"keys": ["transfer:12", ...]}`: pause or resume items; one result per key |
| `POST /local/queue/{file_id}/{move_up,move_down,move_first,move_last,skip}` | Reorder or skip one item |
| `GET /local/downloads`, `DELETE /local/downloads/{id}` | Active downloads; cancel one: stop it, delete the partial file and take it out of the queue (404 if unknown) |
| `GET /putio/files?parent_id=`, `GET /putio/files/{id}` | Browse Put.io |
| `DELETE /putio/files/{id}` | Delete from Put.io; 409 when the file is queued, downloading or paused |
| `POST /putio/files/delete` | `{"file_ids": [1, 2]}`: delete several with one Put.io call; 409 (nothing deleted, names in `details`) when any is queued, downloading or paused; 400 for an empty list |
| `GET`/`POST /putio/transfers`, `DELETE /putio/transfers/{id}` | List, add (`{"url"}` or `{"file_data"}`, with an optional `"choice"` as in `PUT …/choice`, or `"choose_first": true` to hold it until its files are picked), remove transfers. Listed transfers carry `choice`: `"pending"` or `"chosen"` when their files were picked by hand |
| `POST /putio/transfers/{id}/retry` | Retry a failed transfer; answers with the transfer |
| `GET /putio/transfers/{id}/files` | The transfer's files for the file picker → `{"transfer_id", "name", "ready", "choice": null \| {"others", "pending"}, "files": [{"file_id", "path", "size", "wanted", "state", "waiting"}]}`. `ready` is false while Put.io has no files for it; `state` is `none`, a queue status or `done` |
| `PUT /putio/transfers/{id}/choice` | Pick its files: `{"others": "download" \| "skip", "files": [{"path", "wanted"}]}`; `others` is for files not named. `{"others": "skip", "pending": true}` holds it until files are picked. Answers `{"message", "removed"}` (queue rows taken out) |
| `DELETE /putio/transfers/{id}/choice` | Forget the choice, so the folder rules decide again; 404 when it has none |
| `POST /putio/transfers/preview` | `{"file_data": "<base64 .torrent>"}` → `{"name", "files": [{"path", "size"}]}` with the paths a choice uses; nothing is sent to Put.io. 422 when it is not a torrent |
| `POST /putio/transfers/remove` | `{"transfer_ids": [1, 2]}`: remove several with one Put.io cancel |
| `POST /putio/transfers/retry` | `{"transfer_ids": [1, 2]}`: retry each → `{"retried": [ids], "failed": [{"id", "error"}]}` |
| `POST /putio/transfers/clear` | `{"status": "completed" \| "failed" \| "finished", "dry_run": true}`: the transfers in that group → `{"count", "transfers"}`; with `false`, removes them from the transfer list (one Put.io clean, then one cancel for any it left) |
| `POST /putio/cleanup/empty-folders` | `{"dry_run": true}`: find (or, with `false`, remove) empty Put.io folders → report with `removed`, `removed_count`, `kept_protected`, `kept_too_new`, `failures`; 409 while a run is going |
| `POST /putio/transfers/{id}/readd` | Cancel a transfer and add its magnet again to the same folder; answers `{"cancelled_id", "transfer"}`. 400 without a magnet link (nothing cancelled); 500 with the magnet in `details` if the add fails after the cancel |
| `GET /history?action=&name=&limit=&offset=` | History; `name` is a case-insensitive substring |
| `GET /history/stats`, `GET /stats/{downloads,transfers,disk}` | Totals |
| `GET /logs` | Kept log lines, oldest first: `?after=<seq>`, `level`, `target` (module prefix), `q` (text), `limit` (newest n). Adds `last_seq`, `oldest_seq`, `capacity`, `evicted` and `targets` |
| `GET /logs/stream` | The same lines as server-sent events from `after` (default: now): `event: line` with a line, `event: skipped` with `{"count"}` for lines gone before they were sent |
| `GET`/`PUT`/`DELETE /logs/level` | The level in effect and the Logs page's overrides; `PUT {"target"?, "level", "minutes"?}` sets one (no `minutes` keeps it until restart; 400 when invalid, 409 when this process can't change level); `DELETE ?target=<module>` reverts one, `?target=` the overall one, no query all |
| `GET /tailscale` | What Tailscale says about this machine: `state` (`running`, `needs_login`, `stopped`, `starting`, `unreachable`, `not_found`), `via`, `version`, `dns_name`, `tailnet`, `magic_dns`, `addresses`, `https`, `userspace`, `owner_login`, `serve`; plus `urls` (the addresses that open putio-sync over the tailnet, HTTPS `serve` first), `hints`, `tailnet_bind` or `tailnet_bind_error`, `settings` and this request's `identity`. Never fails: a missing Tailscale is a state |
| `GET /listen` | What this process listens on: `api` (`configured`, `effective`, `listening`, each entry with its `addresses` or why it is `waiting`, `port`, `tailnet_only`, `env_override`), `metrics` (the same, plus `enabled`), `engine` and `server_flags` (whether `server --bind/--port` replaced the list) |
| `POST /settings/network/check` | The `network` PUT body → what each entry would listen on, `this_page` (`kept`, `cut_off` or `unknown`: whether the page you're on would still reach putio-sync), `listened_on`, `ui_at`, `warnings` and `applies_now` (true under `daemon`, where a save moves the listeners at once); saves nothing |
| `GET`/`PUT /settings/{download,watcher,cleanup,logging,notifications,precheck,tailscale,network,hooks,plugins}` | Settings (see above). The `precheck` GET adds a read-only `effective` list: per category and watch folder, whether it's checked, the minimum size and the wanted types with the rule they come from |
| `POST /settings/{group}/preview` | The group's PUT body → `{"valid", "error", "changes": [{"key", "before", "after", "live"}], "when", "risks"}`; writes nothing |
| `POST /settings/notifications/test` | Body: the `smtp` object from `GET /settings/notifications` (a masked password means the saved one). Sends a test email now, on or off, and answers `{"ok": true}` or `{"ok": false, "error": "..."}`; 422 for settings that do not validate. The `notifications` GET adds a read-only `smtp_status`: sent and failed counts since start, `held` (email waiting for the quiet hours to end) and the last email |
| `GET /settings/status` | How the running config was applied: `generation`, `source` (`startup`, `api`, `file`), `applied_at`, `last_error` (why the last hand edit of `config.toml` was refused) and `pending_restart` (`section.key` of saved settings that wait for a restart) |
| `GET /settings/assistant` | Per group: what each field affects, the fields that apply live, the defaults; and the risks of the running config |
| `GET /settings/export` | The settings as a TOML file, without `[auth]`, `api.auth_token` and `[arr]` |
| `POST /settings/import` | `{"toml": "...", "apply": false, "confirm_exec"?}` → a preview with `changes` (dotted keys), `risks`, `unknown` and `ignored`; with `true`, saves it and adds `message`. A file that adds or changes a hook command, `subtitles.transcription.ffmpeg_path` or `plugins_dir` shows a danger risk and `needs_confirm_exec`, and applying it needs `"confirm_exec": true`. 400 for invalid TOML (line number only), a refused config, a file over 1 MB or a missing `confirm_exec` |
| `GET /stats/forecast` | When the download disk (`local`) and the Put.io account (`putio`) fill at the rate of the last week: `state` (`filling`, `not_enough_data`, `not_growing`, `full`), `days_left`, `full_at`, `rate_bytes_per_day`, `total_bytes`, `used_bytes` |
| `GET /stats/releases?range=` | Rejected releases and bytes kept off the NAS, by stage and reason; magnet lookups by cache; fallbacks to Put.io; report counts with the top file types and trackers |
| `GET /releases/reports?range=&format=json\|csv` | The rejection and flag reports as a download: file types, sizes and tracker hosts, never a link, magnet or passkey |
| `GET /releases/flags?file_id=&history_id=&arr_hash=&report_id=` | The flags on up to 200 releases, and which of the `file_id`s a Radarr/Sonarr item holds |
| `POST /releases/flags` | `{"target": {"file_id": 1}, "kind": "fake" \| "not_fake", "note", "blocklist"}`: flag a release. With `blocklist` on a Radarr/Sonarr item, it fails, its Put.io files are deleted and it's blocklisted (not under `dry_run`) |
| `DELETE /releases/flags/{id}` | Undo a flag. A blocklist already sent isn't undone |
| `GET /local/watcher/status`, `GET /local/workers` | Watcher and worker state |
| `GET /bandwidth` | The download limit in force: `limit`, `bytes_per_sec`, `source` (`default`, `schedule`, `pause`, `slow`), `entry`, `override`, `next_change`, `local_time`, `utc_offset`, `slow_limit_bytes_per_sec`. Also the `bandwidth` section of `GET /status` |
| `PUT /bandwidth/override` | `{"mode": "pause" \| "slow", "minutes": 60}` (1 to 1440, default 60) → the `GET /bandwidth` body; 400 for anything else |
| `DELETE /bandwidth/override` | Back to the schedule now; fine when nothing is in force |
| `GET /verify` | `{"enabled", "status", "last_run", "problems"}`: the run going now (`state` `idle`, `running`, `paused`, `waiting` or `stopping`, with counts and progress), the last run, and open problems |
| `POST /verify` | `{"paths"?: [...], "report_only": false}`: start a verify run over everything, or over those files and folders → 202 with the status; 409 while one runs, 400 when no path is a downloaded file, 503 without a database |
| `POST /verify/{pause,resume,stop}` | Steer the run → the status; 409 when there is none (or, for resume, it isn't paused) |
| `GET /hooks` | Each hook with its kind, cut-down target, events, timeout, waiting events and last 20 runs |
| `POST /hooks/test` | `{"name": "..."}`: send a `hook.test` event to that hook and answer with the run; 404 for an unknown hook, 409 while a test of it runs |
| `GET /plugins` | The plugins folder and each plugin with its source, state, manifest (events, permissions, config fields), hosts needed and approved, waiting events and last 20 runs; never a secret value |
| `POST /plugins/test` | `{"name": "..."}`: send a `plugin.test` event to that plugin, even when it is off, and answer with the run and its logged lines; 404 for an unknown plugin, 409 while a test of it runs, 422 when it cannot load |
| `POST /plugins/reload` | Read the plugins folder again → `{"message": "Reloaded 7 plugins"}` |
| `POST /plugins/action` | `{"name", "action", "input"?, "config"?}`: run a plugin's settings action (Sign in with Plex, Load libraries) with unsaved non-secret `config` values for this call; answers `{message, code, open_url, choices, next, done, run}`, plus `saved` (key names) and `config` when it saved values. Saved secrets are never returned. 404 unknown plugin or action, 409 while one runs, 422 when it fails |
| `POST /plugins/install` | `{"url"}`, `{"wasm"}` (base64) or `{"manifest", "entry"}` (base64), plus `"replace"?`: install a plugin into the plugins folder, turned off → `{"name", "message"}`. A URL must be http or https and name a public address (see `PUTIO_SYNC_ALLOW_LOCAL_FETCH` above), at most 16 MiB, with redirects only on the same host and never from https to http. 400 bad body, 409 a plugin of that name exists (send `"replace": true`), 422 not a plugin or the download failed |
| `GET /plugins/registry` | The plugin registry's list (059) → `{"enabled", "url", "fetched_at", "error", "skipped", "plugins"}`; each plugin has its links, events, sync rules, hosts, the release offered and a `state`: `available`, `installed`, `update`, `needs_newer` or `name_in_use`. Kept for 6 hours; `?refresh=true` fetches now. A failed fetch keeps the kept list and sets `error` |
| `POST /plugins/registry/install` | `{"name"}`: install a plugin from the registry's list; the release's SHA-256 and manifest are checked first, and it starts off → `{"name", "message"}`. 404 not listed, 409 its state does not allow it (already installed: use update), 422 the download or a check failed (nothing written) |
| `POST /plugins/registry/preview` | `{"name"}`: what updating a registry plugin would change, from the release checked but not written → `{"name", "from", "version", "sha256", "notes", "diff", "changed"}`; `diff` has `hosts`, `settings`, `events` and `hooks`, each `{"added", "removed"}`; `changed` lists files edited since install. 404 not from the registry, 409 no newer release |
| `POST /plugins/registry/update` | `{"name", "sha256", "replace_changed"}`: update to the release the preview showed, keeping settings → `{"name", "message"}`. 409 the release changed since the preview, or files were edited and `replace_changed` is not set; 422 the new version does not load (the old one is put back) |
| `POST /plugins/registry/remove` | `{"name"}`: delete a registry plugin's folder; its settings are kept → `{"name", "message"}`. 404 not from the registry |
| `GET /plugins/workbench` | The plugin workbench (feature 055) → `{editor, dir, starters, events, file}`: whether the editor is on, the plugins folder, the starter templates, a sample `data` per event type and a sample file for sync hooks |
| `PUT /plugins/workbench/editor` | `{"enabled": true}`: turn the plugin editor on or off (`plugin_editor`) |
| `POST /plugins/workbench/new` | `{"starter", "name"}`: make a plugin folder from a starter (webhook-notifier, store-counter, tick-poller), turned off. 403 editor off, 400 bad name, 409 name taken |
| `GET /plugins/workbench/source/:name` | A plugin's files → `{name, runtime, source, editable, files: [{path, text, version}], other_files}`. Bundled and WASM plugins are read-only |
| `POST /plugins/workbench/check` | `{"manifest", "script"}`: check without saving → `{problems: [{file, line?, message}]}` |
| `PUT /plugins/workbench/source/:name` | `{"manifest", "script", "versions", "force"?}`: save a folder Lua plugin (the old files kept as `.bak`) and reload only it → `{problems, message}`. 403 editor off or read-only, 409 changed on disk since it was read (send `"force": true`) |
| `POST /plugins/workbench/copy/:name` | Copy a bundled plugin into the plugins folder; the copy replaces it. 403 editor off or already a folder |
| `POST /plugins/workbench/run` | `{"name", "call", "real"?, "reply"?, "manifest"?, "script"?}`: call one plugin function (`call.kind` event, tick, health, action or hook) → the run with its result, line, duration, memory, logs, HTTP requests (secrets masked), file writes and the store before and after. A dry run unless `"real": true`: requests are recorded and answered with `reply`, the store is a scratch copy. Unsaved `manifest`/`script` need the editor. 404 unknown plugin, 409 while one runs |
| `GET /plugins/workbench/runs` | The last 20 workbench runs, newest first |
| `POST /plugins/workbench/runs/:id` | Run one of them again; 404 when it is gone |
| `GET /events/schema` | The JSON Schema of the events (see [EVENTS.md](../../../EVENTS.md)) |
| `GET /doctor` | The latest doctor report; 404 before the first run |
| `POST /doctor/run` | Run every check now and answer with the report (a run already going is joined, not repeated) |
| `POST /doctor/fixes/{fix}/preview` | Check again and list the items the fix would act on; changes nothing |
| `POST /doctor/fixes/{fix}/apply` | `{"items": ["key", ...], "confirm": true}` → `{"done", "skipped", "failed", "check"}`. Only items that still qualify are touched. 400 without `confirm` for a fix that deletes, 404 for an unknown fix, 409 while an empty-folder cleanup runs |
| `GET /library` | The last Library check comparison: `{"snapshot": {...}}`, or `{"snapshot": null}` before the first. Calls nothing |
| `POST /library/refresh` | List Put.io and compare again; changes nothing. Within a minute of the last, or during one, it answers with the comparison there is. 503 when Put.io can't be used |
| `POST /library/fix` | `{"fix": "download" \| "requeue" \| "delete_putio", "items": ["key", ...], "confirm": true}` → `{"done", "skipped", "failed", "snapshot"}`. Acts only on rows of the last comparison that offer that fix, after checking each again. 400 for an unknown fix, no items, over 200 items, or `delete_putio` without `confirm`; 409 before the first comparison |
| `GET /arr` | The Settings card: the download client (enabled, username, connection values, download folder) and the applications with their categories and path check. Never the password or API keys |
| `GET /arr/status` | The Status card: `{"enabled", "clients_seen", "items"}` |
| `PUT /arr/client` | `{"enabled", "username", "password"}`; an empty password keeps the current one. Applies without a restart; 400 when turned on with no password |
| `POST /arr/applications` | Add an application (`{"kind", "name", "host", "port", "ssl", "url_base", "api_key"}`) → 201 `{"index"}`; 400 for a duplicate URL |
| `PUT`/`DELETE /arr/applications/{index}` | Edit (an empty key keeps it) or remove one; the app itself is not changed |
| `POST /arr/applications/test`, `POST /arr/applications/{index}/test` | Test form values or a saved application → `{"ok": true, "app", "version", "categories", "client_present", "path_check"}` or `{"ok": false, "reason", "detail"}` |
| `POST /arr/discover` | Look for Radarr and Sonarr for up to 10 s → `{"instances", "tried"}`; 409 while one runs |
| `POST /arr/setup/preview` | What setup would change; changes nothing |
| `POST /arr/setup` | `{"target": {"url"} or {"application"}, "api_key", "category", "remember", "disable_blackhole"}` → `{"outcome": "created"/"updated"/"unchanged"/"failed", ...}` |
| `POST /arr/setup/check` | `{"target", "api_key", "host"}` → `{"ok", "app", "host", "folder": {"path_check", "proposal", "found", "looked"}, "folder_error", "recommendations"}`; changes nothing in the app |
| `POST /arr/setup/mapping` | `{"target", "api_key", "host", "proposal"}`: makes the confirmed mapping → `{"ok": true, "done", "path_check"}`, or `{"ok": false, "reason": "changed", "proposal"}` when the check now proposes something else |
| `POST /arr/setup/recommendation` | `{"target", "api_key", "name"}` with `completed_download_handling` or `import_extra_files` → `{"ok", "recommendations"}` |
| `GET /rules` | Folder rules, presets (built-in and your own, with the rules using each) and the global defaults |
| `GET`/`PUT`/`DELETE /rules/folder/{id}` | A folder's rule and its effective settings, each with the rule it comes from; `PUT` an empty body clears it; 400 for the root |
| `POST /rules/delete` | `{"path": "Shows"}`: remove a rule by path |
| `PUT`/`DELETE /rules/presets/{name}` | Add or change a preset (`{"only": [...]}` or `{"block": [...]}`); `DELETE` resets a built-in, or 409 while rules use it |
| `POST /rules/preview` | `{"folder_id", "rule"}`: what each file below the folder would get, without saving or deleting |
| `GET /rules/decisions?limit=`, `POST /rules/decisions/clear` | Recently blocked or skipped files and the rule that decided; 503 without a database |

The legacy `/api/*` placeholder routes are removed, and no CORS headers are sent: the
UI is served from the same origin, and non-browser clients are unaffected.
