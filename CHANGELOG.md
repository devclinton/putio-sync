# Changelog

User-facing changes to putio-sync. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Every change that a user would notice adds a line under **Unreleased** in the
same commit. Builds from main (the edge snap, the `:main` Docker image) carry
this file and show the Unreleased section with the build; a release renames it
to the version. Changes from before October 2026 are in the per-crate
changelogs, such as [putio-sync-cli/CHANGELOG.md](putio-sync-cli/CHANGELOG.md).

## [Unreleased]

### Added

- `putio-sync queue retry [ids]` queues failed downloads again, in their old place; with
  no ids, every failed one.

- Settings, Downloads has a Tidy folders card for `[download.layout]`, with an example of
  where an episode and a film would land. `GET` and `PUT /settings/download` carry the
  same values as a `layout` object; a `PUT` without it leaves the layout as it is.

- `[download.layout]`: downloads can land in tidy folders, `TV Shows/Show/Season 01/Show -
  S01E02.mkv` and `Movies/Movie (Year)/Movie (Year).mkv`, inside the download folder, with
  the naming Organise uses on Put.io. Off by default. Radarr's and Sonarr's files keep
  their path and a plugin's folder or name wins.
- `[logging] color = "auto" | "always" | "never"` and a `--color` flag for one run choose
  when console log lines are colored. The default, `auto`, colors them on a terminal only,
  so a log in a file, a pipe or `docker logs` no longer carries escape codes;
  `color = "always"` brings them back.
- Settings, General, Appearance has a Contrast choice. More uses a higher-contrast palette
  in light and dark, for every accent: text, accent and status colours that are 7:1 on
  every surface, and borders that are 3:1. System (the default) follows the system's increase-contrast setting;
  Standard keeps the usual palette. Saved in the browser.
- Settings, General, has a Display card: choose a 12-hour or 24-hour clock, year-month-day
  dates, and decimal (1000, kB) or binary (1024, KB) file sizes. Saved in the browser, and
  the defaults are what the UI showed before.
- Quiet hours for email notifications: `[notifications.smtp] quiet_hours = "22:00-07:00"`
  (also in Settings, Notifications). Email from those hours is held and sent as one
  summary when they end; a restart in between loses what was held. Times are the
  daemon's local time (set `TZ` in Docker). Hooks and notifier plugins are not held.
- Settings, General, Appearance has Text size (Default, Large, Larger) and Motion (System,
  Reduced) choices. Saved in the browser.
- The Files, put.io and Transfers lists in the web UI have a Columns menu: untick a column
  to hide it. Remembered per list in the browser.
- Settings, General, Appearance has a Density choice: Compact tightens table rows so more
  of a long list fits on screen. Saved in the browser; phones keep the comfortable rows.
- The web UI remembers the sort order of the Files, put.io and Transfers lists in the
  browser. A link that names a sort still wins, and "Default order" forgets it. The filter
  is not remembered.
- The doctor warns when the database is on a network share (NFS, SMB/CIFS, AFP, WebDAV,
  9p), where SQLite locking is unreliable, and suggests a local disk.

### Security

- Updated the bundled SQLite to 3.54 (libsqlite3-sys 0.40) for RUSTSEC-2026-0459, where
  a crafted database and `-wal` file pair could make queries return stale memory.

### Fixed

- A download that finished takes only its own queue row out of the queue. When the row
  was cancelled and queued again, or claimed by another worker, while the download was
  finishing, the new row was removed.
- Cancelling a download (**Stop and remove** on the Queue page,
  `DELETE /local/downloads/{id}`) stops it, deletes the partial file and takes the file
  out of the queue, as the button says. It set the file back to waiting without
  stopping it, so the download went on and the file was downloaded again. Radarr/Sonarr
  removals that cancel a running download stop it too.
- With two or more download workers, a file cancelled while downloading and picked up
  again by another worker is no longer marked failed when the first download fails.
  Each claim of a queue entry now carries its own token, and a worker settles only its
  own claim.
- `queue list`, `queue stats` and `transfers list` refuse an `--output` format they do
  not have, as `history` and `stat` do. They printed the table instead.
- `health` fails when the download folder is held (missing, not confirmed, not
  writable), and says why and what to do. It reported a healthy system while every
  download was on hold. A container that uses `health` as its health check now shows
  unhealthy until the folder is confirmed or the share is back. `status` no longer
  writes a second test file into the download folder; the folder check's own
  short-lived one is written only in a folder that is not held.
- `login` changes only the sign-in in an existing config file. It rewrote the whole
  file, which dropped comments and settings from a newer version, replaced `~` paths
  with full ones and wrote out every default. The file is still made private (0600)
  before the token goes in.
- `history` and `stat`: `--until` includes the day it names. It stopped at the start of
  that day in `history` and left the day out in `stat`, so asking for a single day
  (`--since` and `--until` the same) showed nothing or only midnight's entries.
- `history`: the "of N entries" total counts what `--since` and `--until` match, not the
  whole history.
- `history` and `stat` refuse an `--output` format they do not have. They printed the
  table instead, which a script reading JSON could not tell from a result.
- A file paused just as its download fails stays paused. The worker marked it failed
  whatever its queue entry said by then, which undid the pause.
- `putio-sync transfers add movie.magnet` adds the magnet link the file holds, as the docs
  have always said; it was refused as an invalid source. `transfers add --watch <folder>`
  without `--daemon` adds the folder's `.magnet` files too. A `.magnet` file that holds no
  magnet link is refused before anything is sent; in a folder scan it is skipped with a
  warning and the run ends with an error.
- `putio-sync transfers add` says "File not found" for a `.torrent` file that is not
  there, instead of "Invalid source", and has its own message for a folder and for a file
  of another kind. Every source is checked before anything is sent, so a typo in the last
  one no longer fails after the earlier ones were added.
- `putio-sync queue pause`, `resume`, `remove` and `priority` no longer report success for
  an id that is not in the queue: they say which ids were left alone and why, and exit
  with an error. `queue pause` now only pauses files that are waiting (a running download
  was marked paused while it carried on; pause it in the web UI), and `queue resume` only
  resumes paused ones, so it no longer queues a finished file again.
  `queue resume` on a failed file used to retry it; use `queue retry`.

- A watch folder file that reuses the name of one uploaded earlier, with different
  content, is uploaded. It was taken for the earlier file until the next restart: left
  alone, or deleted or archived without being sent to Put.io.
- A watch folder file that takes the name of one already cleaned up, with the same size
  and modified time but different content (a copy that preserves times), is uploaded. It
  was deleted or archived without being sent. On Linux and macOS a kept file replaced
  that way is uploaded too.
- `files delete --before` leaves out a file whose creation date is missing or cannot be
  read, and says so; for a file named by id it stops instead. Such a file used to stay in
  the delete list, and a date cut short crashed the command.
- Two processes opening an older database at once (a command while the daemon starts) no
  longer fail with "database is locked" when the database still uses the older journal
  mode, or when its pipeline table from before 0.2.0 needs rebuilding.
- `queue list`, `history`, the `files delete` preview and the download progress bar no
  longer crash on a long file name with characters outside ASCII (Japanese, accents,
  emoji).
- Removing a finished item in Radarr or Sonarr, freeing up space and the storage budget
  no longer delete a Put.io file while a verify run's problem with its local copy is
  open: a mismatch from a report-only run or on a file changed after download, or a local
  file found missing or unreadable. The Put.io copy is kept until a later check passes.
- `status` shows the real number of queued, active, recently completed and failed
  downloads. It always showed 0, whatever the queue held.
- Commands other than `daemon` and `server` write their log lines to stderr, so a result
  on stdout (`-o json`, `--json`, `--csv`) can be piped without `--quiet`. The log lines
  used to come first on stdout: a script that reads them from stdout must read stderr
  now. This includes `transfers add --watch`.
- A verify run no longer downloads over a file that was changed on disk after it was
  downloaded, by a post-processing script for example. It reports the mismatch and
  leaves the file alone.
- `queue`, `history`, `stat`, `transfers` and `queue add` stop with an error naming the
  config file when it cannot be read or parsed. They ran on default settings instead, so
  a typo in the file showed an empty queue or history.
- `login` stops with an error when the config file is there but does not load, and leaves
  it alone. It used to sign in, then save a new default config over it, losing every
  other setting.
- A file downloaded again over its earlier copy, after a verify run found a mismatch,
  now updates its download record. The record kept the old copy's date and check
  result, and the new copy's check was not saved.
- Commands no longer print lines about reading the config file ("Config::load - checking
  path", "TOML parsing successful") to stderr on every run.
- Free up space and the storage budget no longer delete a Put.io file on the strength of
  a same-size local file that was already on disk and never compared with it. Such a
  file may be a different one, so its Put.io copy is kept. A file putio-sync downloaded
  still counts, and so does an existing file whose checksum matched, which is now
  recorded. Existing files that were skipped earlier stay off the list until a verify
  run matches their checksum.

- Running a command while an upgraded daemon starts no longer makes one of the two fail to
  open the database with "duplicate column name". When it was the daemon, it ran without
  its database until the next restart.

- Removing a finished item in Radarr or Sonarr no longer deletes its Put.io files when a
  local file of the same size was already on disk and never compared with Put.io's. It may
  be a different file, so the Put.io copy is kept, and the log says so. The same goes for a
  file that a verify run found bad and queued to download again.

- The right API token or a signed-in session now gets in while its IP is locked out
  after failed attempts. Behind a reverse proxy or `tailscale serve` every client shares
  one IP, so a client with a stale token could lock the owner out. Startup now warns
  when `api.auth_token` is shorter than 24 characters.

## [0.6.1] - 2026-12-14

### Fixed

- Release builds of the Linux binaries and the hardened Docker images work again. A
  Dependabot bump had left `Dockerfile.dhi` pinned to an empty base-image digest, so the
  0.6.0 release stopped before publishing; its changes ship in 0.6.1.

### Security

- Updated lettre (SMTP notifications) to 0.11.26 for its published advisories, including
  SMTP command and header injection through line breaks.

## [0.6.0] - 2026-12-10

### Added

- Real-Debrid fails safe (071, polish; experimental, tested against stand-in servers
  only). With `existing = "ignore"`, a torrent putio-sync added is never shown or deleted
  as someone else's, nor someone else's as putio-sync's: when the database cannot be read
  the list fails instead of looking empty, a record that could not be written is written
  again, and the one-shot commands read the same record as the daemon. Adding Real-Debrid
  beside another provider (with `login --provider`, a pasted token or a code) writes
  `existing = "ignore"` into its section, so signing out of Put.io later never turns it
  into "download every torrent"; startup logs the setting in effect. A torrent Real-Debrid
  accepted but could not start is shown, not reported as failed; an unfinished torrent is
  never deleted whole by `files delete`; a pasted token is no longer undone by the old
  code sign-in renewing itself, and a failed renewal waits 30 seconds before the next
  try. With Put.io and Real-Debrid together, one that cannot be reached no longer fails
  the other's transfer list, and a sync pass that could not list it keeps its records
  (stream marks, file choices) instead of forgetting them. Real-Debrid's tokens are
  masked in logs like Put.io's. `[arr.categories.<name>]` matches the category whatever
  its case or slashes. The API answers 502 when a provider does not answer for its usage,
  404 when signing out of a provider never signed in, and 400 for a provider choice it
  cannot use. `transfers list` no longer stops on a name with non-ASCII letters, and its
  ID column fits Real-Debrid's ids. `putio-sync login --provider real-debrid` with no
  config file yet makes Real-Debrid the install's provider.
- A guide, [Use Put.io and Real-Debrid together](site/book/src/guides/two-providers.md),
  and the Real-Debrid page reworked as a provider page: how it differs from Put.io,
  setting it up alone or beside Put.io, and what works (071, step 10). The README
  mentions Real-Debrid (experimental).
- `[providers.real-debrid] existing = "ignore" | "download"` (071, step 9; experimental,
  tested against a stand-in server only): with `"ignore"`, the default beside Put.io, only
  the torrents putio-sync added are listed and downloaded; `"download"`, the default when
  Real-Debrid is the only provider, takes every torrent. The torrents putio-sync added and
  which of their files are downloaded are kept in the database, so a restart loses
  neither. On Put.io nothing changes.
- Retry and search on Real-Debrid (071, step 9; experimental, tested against a stand-in
  server only). Retry deletes a failed torrent and adds it again from its hash, in the web
  UI, the API and `putio-sync transfers retry rd:…` (which prints the new id); if adding it
  again fails, the error gives the magnet link to add by hand. Search finds finished
  torrents, their folders and chosen files by name with one list call; with Put.io and
  Real-Debrid together it asks both. `transfers retry` takes either provider's id. On
  Put.io nothing changes.
- The one-shot commands work with Real-Debrid (071, step 8; experimental, tested against
  a stand-in server only): `files list`, `download`, `files delete`, `transfers list`,
  `transfers add`, `transfers cancel`, `queue add` and `files free-space` take
  `--provider putio|real-debrid`. With no `--provider` they list what every provider in
  use holds (`transfers list` adds a Provider column when there are several) and send an id to the
  provider that holds it; Real-Debrid ids start with `rd:`. `files free-space` on
  Real-Debrid says it has no storage quota and shows the torrents running and the premium
  days left. `files clean-empty` and folder paths stay Put.io's (retry on Real-Debrid came
  in step 9, above). A Put.io-only install sees the new option and nothing else changes.
- Download folder guard (073): downloads wait when the download folder is missing, has no
  `.putio-sync-folder` marker, can't be written to, or stops answering (a share that is not
  mounted), and start again on their own within a few seconds once it is back. While they
  wait, nothing is deleted from Put.io. The setup wizard writes the marker into the folder
  you choose. An existing install marks its folder itself when it holds files putio-sync
  downloaded; an empty folder waits until you confirm it with **Use this folder** on the
  Status page or `putio-sync folder confirm`, or turn off **Require folder marker**
  (`download.require_folder_marker`), which needs no restart. The Status page headline, the
  Queue and Active pages, `putio-sync status` and the Doctor's Download folder check say why
  downloads are held and how to fix it, with **Check now** to look again at once. Saving a
  new download folder in Settings asks first and marks it. Hooks get
  `download_folder.unavailable` and `download_folder.back`, and metrics
  `putio_sync_download_folder_held{reason}`.
- Usage and error reports (072): the web UI asks once whether to help improve putio-sync.
  The setup wizard's Review step has a ticked box for it; on an existing install a card
  appears after sign-in with **Yes, help improve** and **No thanks**, and closing it without
  choosing saves nothing. Until you say yes, nothing is recorded or sent; yes records which
  pages and features are used, and UI errors, on your server, and sends a small anonymous
  summary once a day. **See exactly what is sent** shows the JSON. No saves nothing and
  deletes the counts, however you turn it off (Settings, `putio-sync usage-stats disable`,
  the config file or `PUTIO_SYNC_USAGE_STATS=0`; a running server clears them within a minute). **Settings › Advanced › Usage and error reports** changes it later.
- With `PUTIO_SYNC_USAGE_STATS` set, the usage checkbox in Settings and in setup is greyed out
  and says "Set by PUTIO_SYNC_USAGE_STATS", since a saved answer would change nothing.
- `config.example.toml` no longer answers the usage question for you: `[usage_stats] enabled`
  is commented out, so a config copied from it is asked once like any new install. The
  comments explain not set, `true` and `false`, and that `endpoint = ""` keeps counts local.
- The daily usage summary (schema 2) adds which pages, settings and features were used in
  the last 7 days and UI error signatures, as rough buckets. Never messages, addresses or
  paths.
- Five more languages in the web UI and the CLI: Amharic (`am`), Gujarati (`gu`), Kannada
  (`kn`), Persian (`fa`, shown right to left) and Punjabi (`pa`, in Gurmukhi). That makes 39
  languages besides English. These five catalogs are written by hand, not by the
  translation service.
- Release search (068): a search box that finds releases through your own Prowlarr or
  Jackett (the Torznab API) and adds a result in one click. Set the feed address and API
  key under **Settings › Integrations › Release search** or `[search]` in the config
  file; it is off, with no page and nothing sent, until then, and a change needs no
  restart. Results show size, seeders, age and indexer; **Check** runs the release check
  on one result, and **Add** always runs it first and can save into a chosen folder.
  putio-sync holds no indexers: only that server's address and key, which is masked
  everywhere and sent to that server only. Download links are fetched from that server
  alone and never shown. `putio-sync search <words>` lists results (`--json`), and the
  doctor has a Release search check. With Real-Debrid, magnet links and `.torrent`
  files work; folders do not. See the Release search page of the docs.
- **Settings › Providers** (071, step 7; experimental, Real-Debrid tested against a
  stand-in server only): sign in to Put.io or Real-Debrid with a pasted token (checked
  with the provider, then saved to the config file and never shown again), sign out of
  one that is not the default, make another the default, and see how much of each
  account is in use. Real-Debrid has no storage quota, so it shows the torrents running
  and the premium days left. With both in use, Transfers, Put.io, Active and Queue rows
  show their provider, Transfers can be filtered by provider, and its add form has a
  provider choice. New API: `GET`/`PUT /providers`, `PUT /providers/:name/token`,
  `DELETE /providers/:name`, `GET /providers/:name/usage`. A Put.io-only install sees the
  new section and nothing else changes.
- Real-Debrid sign-in with a code (071, step 6; experimental, never run against a real
  account): `putio-sync login --device` shows a code to type at real-debrid.com instead
  of asking for an API token, and the first-run wizard offers the same as "Link with
  Real-Debrid" (its account step now names the provider being set up). The token from
  this sign-in runs out in about an hour; putio-sync renews it before then, and when
  Real-Debrid refuses it, and saves the new one with what renews it under
  `[providers.real-debrid]`. A provider's changed token is used by the running daemon
  without a restart. `putio-sync login --provider putio` adds Put.io beside Real-Debrid
  when Real-Debrid is the default provider.
- `putio-sync login --provider real-debrid` adds Real-Debrid beside Put.io (071, step 6;
  experimental): it asks for the API token, checks it with Real-Debrid and saves it as
  `[providers.real-debrid]`, leaving the Put.io sign-in as it is. Restart to start using
  it. Without `--provider`, `login` does what it always did.
- Choosing the provider when several are in use (071, step 5; experimental):
  `provider = "…"` under `[watch]` sends the watch folders' files to that provider, and
  under `[arr.categories.<name>]` sends that Radarr or Sonarr category's releases to it.
  The API takes `"provider"` on `POST /putio/transfers` and `POST /search/add`,
  `GET /putio/transfers?provider=…` lists one provider's transfers, and each transfer in
  the list says which provider holds it. All of it is left out with one provider. The
  web UI's choice came in step 7 (above).
- Put.io and Real-Debrid in one install (071, step 4; experimental, tested against
  stand-in servers only, never a real Real-Debrid account): add
  `[providers.real-debrid]` with `token = "…"` to the config file and restart, and one
  queue is filled from both accounts, each file downloaded from the provider that holds
  it with that provider's token only. A provider that cannot be reached is skipped and
  the other carries on. What can be done to a file or transfer is decided by the
  provider that holds it. New transfers, watch folders, Radarr and Sonarr go to the
  default provider (Put.io) unless told otherwise (see the entries above). `GET /status`
  gains `providers`, the list of every provider in use. Nothing changes for an install
  without a `[providers.*]` section. See the Real-Debrid page of the docs.
- `.torrent` files and watch folders work with Real-Debrid (071, step 3; experimental,
  tested against a stand-in server only): a `.torrent` added in the web UI, through the
  API or from a release search, and `.torrent` and `.magnet` files dropped in a watch
  folder. The Put.io folder set for a watch is not used there. `GET /status` has a new
  capability, `torrent_file`. Put.io installs see no change.
- Radarr and Sonarr work with Real-Debrid (071, step 2; experimental, tested against a
  stand-in server only). Real-Debrid has no folders, so a category is no longer made
  there: it decides the folder on disk, `<download directory>/<category>/<name>`, as with
  Put.io. A magnet Real-Debrid already holds is answered with the torrent it has. Put.io
  installs see no change.
- `putio-sync daemon` runs with Real-Debrid (071, step 1; still experimental and not run
  with a real Real-Debrid account). Before, only `putio-sync server --download` did. The
  jobs Real-Debrid has no use for are not started and the log says so, and a changed
  `[auth] token` is picked up without a restart. Put.io installs see no change.
- Experimental: Real-Debrid as the cloud provider instead of Put.io (069, step 6). **It
  was written from Real-Debrid's public API documentation and tested against a stand-in
  server only; it has not been run with a real Real-Debrid account.** Set `[provider]
  name = "real-debrid"`, run `putio-sync login` and paste your API token, then run
  `putio-sync server --download`. It adds magnet links, waits for Real-Debrid, downloads
  the files and deletes the torrent afterwards. Not there: folders and what needs them
  (Radarr and Sonarr categories, folder rules), `.torrent` upload and the watch folder,
  subtitles lookup, search, retrying a transfer, `putio-sync daemon`, the browser setup
  wizard, and sign-in with a code. See the Real-Debrid page of the docs. Put.io installs
  see no change.

### Changed

- A quieter log at the default level. The "Starting download sync" line every sync interval
  and the empty-folder cleanup previews (the hourly doctor check runs one) are debug only.
  Real cleanups still log at info.
- Usage stats now tell "not asked yet" apart from "no"; `PUTIO_SYNC_USAGE_STATS=0|1` answers for
  headless installs.
- A download link that the download server says is gone (`410` or `404`) is asked for
  again once in the same attempt, for a provider whose links expire (069, step 6).
  Put.io's links last, so nothing changes for Put.io.
- `putio-sync status`, `putio-sync daemon`, `putio-sync setup` and `putio-sync
  free-space` no longer send the saved token to Put.io when the config names another
  provider (069, step 6).
- New config key `[provider] name` says which cloud provider the install uses (069, step
  5). `putio` is the default, so nothing changes and an existing config file needs no
  edit. Any other name is a config error at startup, and a
  change needs a restart. `GET /status` now lists the provider and what it can do under
  `provider`. What a provider cannot do is switched off and said so (the API answers
  `501`); Put.io can do all of it.
- Internal, with no change in behaviour: the downloader, the API, the Radarr/Sonarr
  service, storage and the pre-check reach Put.io through a provider interface (069, step
  1), the groundwork for other cloud providers. Put.io is the only provider.
- Internal, with no change for Put.io: a provider can say its download links expire (069,
  step 2). For such a provider no link is stored with a queued file, and each retry of a
  download asks for a new one. Put.io's links last, so its queue rows and retries are as
  they were.
- Internal, with no change for Put.io: a file or transfer id can be a text as well as a
  number (069, step 3), for providers whose ids are not numbers. Eight database tables
  are rebuilt once, when this version first opens the database, so their key can hold
  either; every row is kept, Put.io's ids stay numbers in the database and in the API,
  and an earlier version still opens the database afterwards.
- Internal, with no change for Put.io: the code between a provider and the database
  holds such an id as it is (069, step 4), so a provider with text ids can be added.
  Put.io's ids are the same numbers in the API, events, hooks, plugins, logs and the
  database. One message differs: `queue pause`, `resume`, `remove` and `priority` given
  something that is not an id now say `"x" is not an id`.
- The edge snap follows main again: each push to main that passes CI is built and released
  to `--edge`, with its commit in the version (`0.1.1+git1a2b3c4`).
- The README is one page (065): what putio-sync is, how to install it, a quick start and
  links. Everything else it held is in the [docs](https://devclinton.github.io/putio-sync/docs/),
  one page per topic, with the same headings; the README keeps an entry for each old
  section, so links into it still land on something that points to the new page. The docs
  gain a [config reference](https://devclinton.github.io/putio-sync/docs/config-reference.html)
  generated from the code: every setting with its type, default, environment variable and
  whether a change applies live or needs a restart. The tests fail when that page is out
  of date (`make config-reference` rewrites it).
- The Plex, Jellyfin and Emby plugins refresh an item once, when its `pipeline.finished`
  arrives, when they run under the daemon (057). So the server scans after subtitles and
  translations are saved, not after each file. `wait_for_pipeline = false` in the plugin's
  settings keeps the per-folder grouping; a one-off `putio-sync sync` is unchanged.
- Dependencies: sqlx 0.9, argon2 0.6 and sysinfo 0.40. Every query that builds its SQL at run
  time is now marked as checked (only fixed column lists, `?` placeholders and quoted paths go
  into the text; values are bound). Password hashes saved by earlier versions still verify.
- Dependencies: wasmi 2.0.3, since 2.0.2 was yanked.
- Hot reload (part 1): hand edits of the config file and saves through the API now reach the
  running services without a restart, through one shared path. `watch.refresh_cycle` sets the
  daemon's watch interval live. `--watch-interval` and `--download-interval` no longer have
  defaults; when given, the flag pins that interval for the run. An invalid hand edit is
  refused: the running settings stay, and the error is logged once per distinct file content.
  A settings import now also applies logging, Tailscale, organiser, updates, DLNA and
  arr settings at once. The daemon warns, for one release, when the config fails validation.
- Hot reload (part 2): the Settings page shows a banner when a hand edit of the config file
  was refused (the earlier settings keep running) and lists saved settings that wait for a
  restart, from the new `GET /settings/status`. One list in core says which settings need a
  restart. Watcher saves under `daemon`, including `enabled` and `delete_after_upload`, now
  apply at the next scan, and logging saves apply at once.
- Hot reload (part 3): under `daemon`, the API and metrics listeners follow the config. A new
  `[api] bind` or `[metrics] bind`, `tailscale.tailnet_only`, and turning metrics on or off or
  changing its `path` or `detail` apply without a restart, from a save or a hand edit. New
  addresses are bound before the old ones close. Settings and `POST /settings/network/check`
  (new `applies_now`) say so; `server` still binds once.
- Hot reload (part 4): under `daemon`, a new `[auth] token` (from `putio-sync login`, a save or
  a hand edit) applies from the next Put.io request, with no restart. `[auth]` is no longer
  listed under **Restart to apply**.
- Snap Store description: the translated summary is now one short paragraph in each of the seven
  most-spoken languages after English (Chinese, Hindi, Spanish, Arabic, French, Bengali,
  Portuguese), which keeps the description under the store's 4,096-character limit. The English
  feature list adds download verification, bandwidth schedules, the setup wizard, the fake-release
  check, storage warnings, the low-disk hold, subtitles, the qBittorrent Web API and the 35 web UI
  languages, and getting started now uses the setup code from `snap logs` instead of
  `snap set api-token`.
- Usage stats receiver Worker: the 4 KB limit now counts bytes and stops reading early (411 without
  `Content-Length`), each field keeps at most 200 distinct values a day, `/summary` is off unless
  `PUBLIC_SUMMARY=1`, and the README covers limits and rate limiting.

### Added

- Library check (063): a new page, `#/library`, and a doctor check compare Put.io, the
  download folder and what Radarr and Sonarr asked for, and list what disagrees: files on
  Put.io that were never downloaded, downloads that are incomplete or fail their integrity
  check, downloaded files that should have been deleted from Put.io, downloaded files
  Put.io no longer has, and finished *arr downloads that were never imported. Each row has
  one fix (download, queue again, delete from Put.io after asking, or a link to the app),
  and rows can be fixed in bulk. Files in progress or left out by a rule are not listed.
  Comparing changes nothing, and Put.io is listed only on Refresh or a doctor run.
  `putio-sync doctor --library` prints the list.
- Download hours (064): `[[download.windows]]` sets the hours downloads may run in, per
  weekday. Outside them the queue waits, running downloads pause, and each waiting row
  says when the hours reopen.
- Disk pause (064): `download.pause_free_space_mb` pauses every download while the
  download folder has less free space, and `download.resume_free_space_mb` (default: 1024 MB
  above it) is where they go on.
- Storage budget (064): `storage.budget_enabled` keeps the Put.io account under
  `storage.budget_used_percent` (default 90) by deleting the oldest files that are
  confirmed downloaded. Off by default; Settings › Put.io › Put.io storage previews what it
  would delete before it can be turned on, and `POST /putio/storage/budget/preview` does
  the same. Runs are listed under Recent runs as "storage budget".
- Forecast (064): the Stats page says when the download disk and the Put.io account fill
  at the rate of the last week, or that it can't tell yet (`GET /stats/forecast`).
- All four are in Settings and apply without a restart.
- qBittorrent API (067): putio-sync now also answers qBittorrent's Web API v2 at `/api/v2/`,
  on the same port and with the `[arr]` user name and password, so tools that only speak
  qBittorrent can use it: autobrr, cross-seed and phone apps such as nzb360. Radarr and
  Sonarr can add it as a qBittorrent client too. Sign-in, add (magnets, links and .torrent
  files), list, properties, files, trackers, categories, pause, resume, delete,
  `sync/maindata` and `transfer/info` are answered; values Put.io has none for (ratio,
  peers, tags) get fixed answers, listed in the README. It is off unless `[arr]` is enabled,
  shares the Transmission API's limit on wrong passwords, and its session cookie is random,
  `HttpOnly` and expires. Settings shows the address, and the docs have a guide for each
  tool.
- Pick files inside a transfer (070): **Choose files** on a transfer, an Active item or a
  queue row shows the transfer's files as a tree with sizes and tick boxes, with **Only this**
  and **All but this** on each file. The choice is for that transfer only, wins over its folder
  rules and filters, survives restarts, and leaves unticked files on Put.io. **Choose files
  first** on the add form shows a `.torrent`'s files before it is added, and holds a magnet
  link so nothing of it downloads until its files are chosen. New routes:
  `GET /putio/transfers/{id}/files`, `PUT` and `DELETE /putio/transfers/{id}/choice`,
  `POST /putio/transfers/preview`; `POST /putio/transfers` takes `choice` or `choose_first`.
- Why a row is waiting (066): each row on the Active and Queue pages that is not downloading
  says why in one line, and links to the setting behind it: a paused bandwidth schedule or
  limit, a timed pause, the Pause local downloads switch, the free space floor, a file too
  big for the space left, or every worker busy. A failed row says what failed and what to do,
  with a link to the troubleshooting guide. `GET /local/queue` rows and `GET /active` items
  carry the reason as `waiting`: a stable `code` plus its fields.
- The CLI in the web UI's 26 languages: help, command output, prompts, table headers,
  the doctor report and the common argument errors. The language is the first of `--lang`,
  `PUTIO_SYNC_LANG`, `language` under the new `[ui]` config section, the system locale
  (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`) and English. `putio-sync languages` lists
  the codes and the one in use (`--json` for scripts). A code putio-sync does not have
  prints one line on standard error and the next choice is used. `--json` and `--csv`
  output, exit codes, log lines and the names of commands and flags stay the same in every
  language; yes/no questions take `y`/`yes` and the language's own word. Translations are
  machine-made and a string without one shows in English. The lite builds carry them too;
  a build without the new `i18n` feature has English only.
- Eight more languages in the web UI and the CLI: Bengali (`bn`), Filipino (`fil`), Hausa
  (`ha`), Marathi (`mr`), Swahili (`sw`), Tamil (`ta`), Telugu (`te`) and Urdu (`ur`, shown
  right to left). That makes 34 languages besides English. A Tagalog locale or `--lang tl`
  gets Filipino. These eight catalogs are written by hand, not by the translation service.
- `GET` and `PUT /api/v1/settings/ui` read and set `[ui] language`. The web UI's Language
  card calls its first option "Automatic" (was "Browser default"): the config's language,
  then the browser's, then English. A language picked in the card still wins in that browser.
- Tours and help (014): each page shows a short tour the first time you open it in a browser,
  with Next, Back, Skip and "Don't show tours"; it never blocks the page. In Settings, the **?**
  next to each card heading explains that group in plain words and links to its guide.
  **Settings › General › Tours and help** shows the tours again.
- After the setup wizard starts the daemon, it shows each Radarr or Sonarr it set up, with
  the folder mapping check and the Completed Download Handling and Import Extra Files
  settings. Each has its own button to fix or turn on; nothing changes in the app until you
  press it.
- More events and plugin callbacks (057). `pipeline.finished` is sent once for every item
  that leaves the pipeline, with `result` (`success`, `warnings`, `skipped`), its folder and
  files, so a hook or plugin can act when an item is fully ready. New health events:
  `putio.unreachable` / `putio.recovered` (once per outage), `auth.expired`,
  `storage.recovered`, `local_disk.low` / `local_disk.recovered` and `arr.unreachable` /
  `arr.recovered`. New activity events: `sync.started`, `download.started`,
  `download.progress` (at most one per file per 10 seconds, only for hooks and plugins that
  list it by name; `"*"` leaves it out), `subtitles.found` / `subtitles.missing`,
  `translation.finished` / `translation.failed` and `cleanup.deleted`. New lifecycle
  events: `daemon.started`, `daemon.stopping` and `config.changed` (section names only).
  All are schema version 1, in EVENTS.md, `GET /events/schema` and the hook editor.
- A plugin can be a pipeline step (057): `step = true` in `plugin.toml`, an
  `on_item(item, stage)` that returns done, `"skip"` or `{ fail = "why" }`, and a `[[hooks]]`
  entry with `stage` and `plugin = "name"` (Settings › Integrations: **Runs**: Plugin). The
  step keeps the required/optional rules, retries and Retry/Skip, and runs on the plugin's
  own queue with its limits. The doctor reports a step whose plugin cannot run.
- Plugins may define `on_config_changed(config)`, called when their own settings are saved,
  and `on_unload()`, called before a reload, a turn-off or a shutdown drops their state, both
  with a short time limit. New examples: `small-item-step` and `batch-digest`.
- Quick setup: the daemon prints a setup link with the code in it. The wizard asks the
  language, links Put.io and asks what you download and how it reaches Put.io (Radarr, Sonarr,
  by hand, a watch folder), then shows the folder rules, release check, Put.io cleanup and
  subtitles that sets up, each with a switch, and starts syncing. "I'll set it up myself" keeps
  the step-by-step wizard. Settings › General › Usage profile asks again and keeps settings you
  changed by hand.
- `sync.interval_secs` (default 300, at least 10) sets how often Put.io is synced, and is
  followed live. `--download-interval` pins it.
- Anonymous usage stats (058, part 2), off by default. With `[usage_stats] enabled = true` and
  an `endpoint`, putio-sync posts one small JSON document a day (random install id, version,
  install kind, OS, enabled feature names, bucketed files per day and library size, crash
  report count). The Settings Advanced card and `putio-sync usage-stats show` print the exact
  document; `GET/PUT /usage-stats` and `POST /usage-stats/reset-id` back them. A failed send
  waits a day. A settings export leaves `[usage_stats]` out and an import ignores it, so a
  shared file can't turn sending on. `packaging/usage-stats-worker/` has a Cloudflare Worker
  that receives and tallies it.

### Fixed
- A Radarr/Sonarr item added as a magnet link with no name is named by its hash until
  Put.io knows the torrent's name, then by that name. It used to show the whole magnet link.
- A Radarr/Sonarr item no longer gets stuck when its transfer finishes on Put.io almost at
  once. The folder sync could download and delete the file before the *arr saw it finish,
  and the item then asked Put.io for the missing file every 20 seconds and was never
  imported. The sync now leaves files to the *arr while one of its items waits on them. If
  an item's file is already gone, the item uses the existing download and finishes, or
  fails once with "files gone from Put.io" (no blocklist) when nothing was downloaded.
- **Delete from Put.io after download** no longer deletes a file that was skipped because
  a local file of the same name and size was already there, unless Put.io's checksum
  matched it. When Put.io has no checksum for the file, the local file may be a different
  one, so the Put.io copy now stays and the log says why. Files that are downloaded, or
  whose checksum matches, are deleted as before.
- **Delete from Put.io after download** no longer deletes a file whose download could not
  be recorded in the database (a full disk, or the database locked for too long). The file
  stayed on disk but counted as not downloaded, and with the Put.io copy gone nothing could
  put that right: Radarr and Sonarr could show it as downloading for good. The Put.io copy
  now stays, the log says why, and the next sync records the file and then deletes it.
- A download folder that is missing, such as a NAS share that is not mounted, is no longer
  created on the disk underneath it, where downloads would be hidden once the share came
  back (073). Downloads wait instead, and Put.io copies are not deleted while the folder
  is missing, either after a download or when a held-back delete comes due; folders
  inside the download folder are still created. Free space is no longer read from the
  disk above a missing folder. `putio-sync download` stops with an error when the
  configured folder is missing; a folder passed with `--download-dir` is still created.
- `files list` and the other tables no longer crash on a long name with accented, CJK or
  emoji characters (the name was cut in the middle of a character), and their columns line
  up when names hold wide or combining characters.
- Every yes/no question now takes `yes` as well as `y`; `queue clear` and `transfers cancel`
  took only `y`.
- Diagnostics report the free space of the disk the working directory is on, by the longest
  matching mount point, instead of the first disk whose mount point matched (often `/`).
- Email notifications try again after 30 seconds, 2 minutes and 10 minutes when the mail server
  doesn't take a message; it counts as failed only after the last try, and turning email off
  stops the retries.
- Setup wizard: a watch folder that doesn't exist yet is created on Finish (it was saved but
  never made), unticking "skip" on a folder clears a skip the config already had, `~` in a
  folder path means the home folder, and Windows is told to start a path with a drive.
- Settings warnings: a folder rule that deletes blocked files now warns when a "Never download"
  pattern is what blocks them, not only an "Only download" one. A hook that is turned off is a
  note, not a warning, and no longer counts as a problem on the section.
- Bandwidth schedule: saving the settings no longer rounds an unedited rate to the MB/s shown
  (1290000 bytes/s stayed 1290000, not 1289748).
- The Transmission RPC for Radarr and Sonarr refuses `torrent-remove` without ids instead of
  answering success.
- Config files accept the API's spelling of `progress_style`, `sort_order` and the notification
  backend (`"ByDate"`, `"PerFile"`, `"None"`) as well as the documented one.
- Organise: a quality tag at the end of a name (`Show.S01E02.720p`) is no longer taken as the
  file's extension.
- DLNA: players see new downloads and organised files without a restart (SystemUpdateID changes
  when a download finishes or a pipeline completes), the server rebinds within a minute when the
  network address changes or the LAN comes up late, folders sort numbers by value (`Episode 2`
  before `Episode 10`), and TVs that only search for `MediaServer:2` to `:4` find it.
- Subtitles: a sample is a whole `sample` or `samples` word in the path, so `Sampler.S01E01.mkv`
  gets subtitles; a `Movie.srt` without a language word counts as an existing subtitle (language
  unknown) and can be translated from.
- Language codes `nb`/`nob` (Bokmål, filed as Norwegian), `ga`/`gle` (Irish), `fil` (Filipino) and
  OpenSubtitles' `pob` (Brazilian Portuguese) are recognised.
- Logs page: with a cursor, `GET /logs?after=N&limit=M` returns the first M lines after N, so a
  client paging forward misses none (it returned the newest M).
- Log redaction: a secret with spaces after `password:` or `token=` is masked whole, not just
  its first word, and a small count such as `tokens: 5` is left readable.
- Storage cleanup checks every folder above a file against the unfinished transfers again just
  before deleting, as the plan did, not only its parent folder.
- The torrent watcher is now always built, so watch folders added while the daemon runs are
  picked up without a restart.
- The free-space hold no longer blocks smaller files behind one that doesn't fit, or flips the
  big file's status on every poll: rows that don't fit stay pending and the next one that fits
  runs. Running downloads' unwritten bytes now count against the floor, so several workers can't
  start together and overshoot `min_free_space_mb`. If the download folder's free space can't be
  read, new downloads wait (with a warning in the log) instead of running unchecked; a folder
  that doesn't exist yet is measured through its nearest existing parent.

### Security

- Crash reports no longer carry file names, library paths or IP addresses: absolute paths,
  IP addresses and long token-like strings are replaced, the last 50 log lines drop their
  fields, and quoted text and file names in log messages are blanked. Source-code locations in
  the backtrace stay.
- Debug logs no longer print request or response headers (the Put.io bearer token, cookies) or
  the query string of a download URL; the Authorization header is marked sensitive.
- The CLI's `--csv` output and `history` CSV now defuse cells that start with `=`, `+`, `-`, `@`,
  tab or carriage return, as the release export already did.
- Subtitle downloads and error answers are read with a size limit (10 MiB and 64 KiB), so a
  hostile endpoint cannot fill memory.
- A resume of a download whose expected size is 0 no longer wraps the `Range` header.

- Plugins can no longer fetch from loopback, link-local or cloud-metadata addresses (a plugin
  host that resolves there is refused); private LAN addresses stay reachable for media
  servers. Set `PUTIO_SYNC_ALLOW_LOCAL_FETCH=1` to allow loopback too.
- WebAssembly plugins' `fd_write` caps its vector count and bytes and stops at the plugin
  deadline; Lua plugins' `string.rep` and pattern functions have size and complexity caps, so
  one long call can't hold a worker past its time limit.
- Plugin registry archives count folder entries toward the 200-entry limit.
- The API now refuses a request whose `Host` is not an IP address, `localhost`, a name with
  no dot, `*.local`, `*.ts.net`, the `public_url` host, or listed in the new
  `[api] allowed_hosts` (421), which stops DNS rebinding. Behind a reverse proxy that passes a
  dotted `Host` on, set `public_url` or `allowed_hosts`.
- `Tailscale-User-Login` from a loopback connection is believed only while `tailscale serve`
  proxies to the port the request came in on.
- Password and Basic sign-in attempts are counted before the slow hash runs, and at most two
  hashes run at once (429 when busy), so a burst can't exhaust memory.
- The Transmission API for Radarr and Sonarr has its own failure limiter, so wrong credentials
  there no longer lock the UI out.
- Setup mode sends the security headers and checks the Host name too, and the setup code
  expires after an hour (a new one is printed on the console).
- The Basic username is compared in constant time, and a wrong username takes as long as a
  wrong password.
- Responses add `Cache-Control: no-store`, `Cross-Origin-Opener-Policy: same-origin` and a
  `Permissions-Policy`, and `Strict-Transport-Security` when `public_url` is `https://`.
- DLNA discovery answers only players on a subnet the server is on, requires `MAN:
  "ssdp:discover"`, allows one reply set per player every 2 seconds and at most 64 pending
  replies, so it can't be used to reflect traffic at a spoofed address.
- The metrics listener now logs its no-authentication warning when it binds a non-loopback
  address (the old warning was never reached). The default bind is unchanged.
- The API, DLNA and metrics listeners cap open connections (512 each) and drop a client that
  takes over 30 seconds to send request headers. Streams have no total time limit. At most 16
  DLNA media streams play at once.
- Made-up Put.io ids asked of the DLNA server are remembered as missing for 60 seconds, and
  no longer mark Put.io unhealthy; at most 8 folder scans run at once.
- DLNA shows a watch folder by its last path component, and discovery and the device
  description no longer announce the exact putio-sync version.
- Plugin actions and health checks get only the hosts and folders you approved, plus the
  ones in the form values sent with the call; a plugin that was never approved no longer gets
  its manifest's hosts and folders just because it was installed. A manifest folder of `/` or a
  drive root is refused.
- Adding or changing a hook command, the ffmpeg path or the plugins folder now shows a danger
  risk and needs `confirm_exec: true` (settings import, `PUT /settings/hooks`); the page asks
  first. The README now says that API access means running commands as the app's user.
- Installing a plugin by URL refuses loopback, private, link-local, multicast and cloud
  metadata addresses (resolved names too, on every redirect) and never follows https to http;
  `PUTIO_SYNC_ALLOW_LOCAL_FETCH=1` lets it reach local addresses.
- A `.torrent` URL sent to the Transmission RPC no longer reaches loopback, link-local or cloud
  metadata addresses, including through redirects; the private LAN stays allowed.
- The legacy `notifications.webhook_url` is shortened in the settings export like hook URLs.
- Test and edit buttons no longer send a saved secret to a different server. The Radarr and
  Sonarr API key, SMTP password, transcription and chat API keys, and the header and env
  values of hooks and the translation callback come back from storage only when the address
  is the one they were saved for (host and port for SMTP; scheme, host and port for web
  addresses, plus the URL base for Radarr and Sonarr). Otherwise the request is refused with
  "Type the API key again to use it with a different server."
- Test results for Radarr and Sonarr, transcription, chat and callback servers show only a
  status such as "The server answered HTTP 401", not the start of the server's reply.
- Radarr and Sonarr discovery ignores a Host header that is not a plain host name or address.
- "Delete local data" from Sonarr or Radarr no longer removes a category folder, the download
  folder, the staging folder, or another item's folder when a torrent has the same name.
- Saving the config no longer leaves a moment where the Put.io token is readable by other users,
  and a new config folder is created private (0700).
- The database, its journal files and the database copies made by `archive db` are readable only
  by their owner (Unix).
- ffmpeg and ffprobe read downloaded media as plain files only, so a crafted playlist can't make
  them open other files or network addresses.
- The updater refuses a release whose signed checksum list was signed for another version, and a
  release that is not newer than the running one.
- The updater writes the new binary with `create_new`, so a planted link next to the binary is
  not followed.
- Update links from release data are shown only when they are https.
- The translation callback checks the token before reading the body, and a failed torrent
  upload no longer reports the temp file path.
- Partial downloads are not written through a symlink placed in the download folder (Unix).
- A request that came through a reverse proxy on the same machine no longer counts as a
  Tailscale sign-in, so a forged `Tailscale-User-Login` header can't get in. Identity sign-in
  still works with `tailscale serve` or a direct tailnet connection.
- Writes made with a Tailscale identity or Basic credentials are refused when the browser says
  they come from another site, or when the Origin doesn't match the address used.
- Signing out now ends that session on the server too, so a copied cookie stops working.
- Webhook, hook and settings views no longer show any part of a URL's path, so tokens in paths
  (Telegram bots, for example) are not exposed. Only the scheme, host and port are shown.
- A config file with a syntax error no longer prints the offending line, which could hold a
  password or token.
- The web UI and API send nosniff, no-referrer, frame-denial and Content-Security-Policy
  headers.
- IPv6 clients are rate-limited by /64.
- Update downloads are capped: 512 KiB for the checksum list and signature, and the listed
  size for the binary.
- Plugins can no longer write through a symlink to a missing path outside their folders.
- Hook item files are created with a random name, private permissions and exclusive creation.
- A warning is logged when the metrics port is open on a non-loopback address; it has no
  authentication.
- Updated lettre (SMTP) and quick-xml (DLNA) to fix their published advisories, and login no
  longer pulls in a second, outdated HTTP and TLS stack.
- The Docker image runs on Alpine 3.24 instead of the end-of-life 3.19, and the Dockerfiles pin base images by digest and build with `--locked` and a pinned cargo-chef.
- Every GitHub Action is pinned to a commit SHA, and Dependabot updates actions, cargo, Docker and npm weekly.
- Release workflows pass each reusable workflow only the secrets it uses instead of `secrets: inherit`.
- Workflow scripts read versions and inputs from environment variables and check the version tag format, so a crafted tag or input can't inject shell commands.
- CI, Homebrew, snap and winget workflows default to read-only `contents` permissions; only the flatpak release upload writes.
- The Homebrew workflow no longer runs the `curl | bash` Homebrew installer, and the tap token is passed only to the push.
- Updated `url` to 2.5.9 (stack overflow on nested `blob:` URLs) and `wasmi` to 2.0.2 (2.0.1 was yanked).
- CI runs `cargo audit` on every change and weekly.
- The Windows installer limits `%ProgramData%\putio-sync` (config with tokens, logs) to SYSTEM and Administrators.
- The snap docs warn that `snap get` shows `snap set` values to any local user and point to the setup-code flow.

### Fixed

- Moving a finished watch-folder item into the library can no longer replace a file that
  appeared there in the meantime; it is saved as `name (2)` and so on instead.
- Starting OAuth sign-in from one address can't push out another address's pending sign-in:
  each address keeps its newest 5.
- Put.io folders with more than 1000 entries are listed completely, so files past the first
  page are no longer treated as missing.
- A file is deleted from Put.io only after the download has been synced to disk and renamed
  into place.
- A file is dropped from the queue only when Put.io says it no longer exists; a network or
  server error keeps it queued.
- Downloads that failed on a dropped connection or a server error are queued again by the next
  syncs, up to three times. A full disk is reported as such and not retried.
- Resuming a partial download checks that the server returned the matching byte range, and a
  download that ends early keeps what it received.
- A crashed download worker puts its file back in the queue instead of leaving it stuck as
  "downloading".
- Changing settings no longer waits for running downloads.
- Retry-After headers are capped and may be dates; POST requests are only retried when they
  are safe to repeat.
- File names made only of dots or with control characters, and folder paths that would leave
  the download directory, are cleaned or refused. Two files whose names differ only in case
  no longer write at the same time.
- The daemon stops cleanly on `docker stop` (SIGTERM): running downloads are paused with their
  partial files kept, hooks and plugins finish their events, and the database is checkpointed
  and closed before exit.
- `[logging] max_backups` now deletes old daily log files.
- Old processed torrents (90 days), Put.io free-up run records (90 days) and download history
  (2 years) are pruned daily.
- A .torrent file still being copied into the watch folder is no longer read half-written and
  rejected; the watcher waits until it stops changing. Upper-case `.TORRENT` and `.MAGNET`
  files are picked up.
- The watch daemon's file events now archive or delete uploaded files like a scan does.
  Archiving onto another filesystem works, and an existing archived file with the same name
  is no longer overwritten.
- `[download]`, `[watch]` and `[sync]` tables load with only some of their keys set, and
  `[watch] refresh_cycle` accepts values above 127.
- `putio-sync health` exits with an error naming the file when the config file exists but
  can't be read, instead of checking default settings.
- The legacy `server` command no longer restarts the same completed transfer download every
  minute.
- A panic in one hook, plugin or pipeline task no longer breaks every later one.
- Database files with `?` or `#` in their path now open.
- Update instructions use the right Flatpak ID (`io.github.devclinton.putio-sync`) and winget
  ID (`devclinton.putio-sync`).
- "Check for updates" in the command palette no longer shows an error when a check ran under a
  minute ago, and a corrupt stored release list no longer keeps the update list empty.
- README and the example configs match the code again: the subtitles settings, the database
  location, the Docker healthcheck and the glob patterns.

### Changed

- The web UI's new strings are translated into all 26 languages. The Queue's bulk retry and
  remove messages are now whole sentences, so they translate too.

- Web UI errors say what to try next: a rejected token, the can't-reach banner, a failed last sync (links to Logs and Doctor), and Retry buttons on the Status and Queue summaries.
- The web UI loads Stats, Doctor, Logs, Settings and Setup the first time they are opened, so the first page load is about 75 KB smaller.
- The download queue has an index on status and priority, so claiming and polling no longer scan the whole table; the daily maintenance also removes completed queue rows older than 7 days.
- The local files page lists folders and sizes them on a blocking thread, so a slow disk no longer stalls the API; the Status page's held-magnet lookup reads only held items.
- The Logs page's "after" cursor stops scanning older lines, so a busy log tail holds the log buffer for less time.
- The CLI no longer prints a startup banner on every command (it broke cron mail and buried real errors), errors show their cause (`Error: Failed to load configuration: expected "=" ...`), a missing Put.io token says to run `putio-sync login` or `putio-sync setup`, and `--help` says which command to run (`daemon` for the sync, watcher and web UI; `server` is the API only).
- New `putio-sync completions <bash|zsh|fish|elvish|powershell>` prints a shell completion script.
- Metrics: `putio_sync_api_requests_total` has new outcomes `rate_limited` (429) and `unauthorized` (401/403) instead of `client_error`; new `putio_sync_api_rate_limit` and `putio_sync_api_rate_limit_remaining` gauges from Put.io's `X-RateLimit-*` headers; new `putio_sync_download_retries_total{reason}` and `putio_sync_sync_failures_total{reason}` counters.
- Logs: a stalled Put.io transfer is logged once at warn when it stalls (repeats at debug); the per-file "Processing", "verified" and "deleted" lines moved to debug, leaving one info line per downloaded file; "Sync complete" is info only when the pass queued, deleted, streamed or failed something.
- The web UI's pages and language catalogs are sent gzip-compressed to browsers that accept it (ETag revalidation unchanged), so the first load over a remote link is several times smaller.
- The Logs page adds incoming lines once per frame instead of one at a time, and a paused tab keeps at most 2000 waiting lines (older ones are counted as dropped), so a debug-level burst no longer freezes the page.
- The Queue page's "Skip" is now "Remove": it asks first, and the message names the file instead of its ID. The cancel-download dialog now offers "Keep downloading" / "Stop and remove".
- Status, Active, Transfers and Doctor keep keyboard focus and open details when they refresh. Success messages stay for 6 seconds instead of 3.
- Watched .torrent and .magnet files stay in the folder after upload unless
  `delete_after_upload = true` or `archive_directory` is set, also when the config has no
  `[watch]` table.
- Lower idle CPU and wakeups: download workers wait for new work instead of polling every
  second, and the pipeline, plugin, email, cleanup, storage, update and held-magnet loops back
  off or sleep until due.
- Downloads checksum faster, use less memory, and reserve disk space up front on Linux.
- `buffer_size_mb` above 1024 is rejected when the config is loaded.
- The doctor stops scanning for partial files after 30 s.
- Release builds use thin LTO, and static Linux builds use the mimalloc allocator.
- The `daemon` flags `--filter`, `--delete-after`, `--delete-empty-folders`, `--watch-only`,
  `--download-only`, `--archive-dir` and `--delete-torrents`, and `download --chunk-size`, are
  hidden from help and warn that they are ignored, naming the config key to use instead.
- A sync lists up to four Put.io folders at a time instead of one, and a plugin filter is
  asked only about files that are not already downloaded or queued.
- The Status page no longer waits on a slow Put.io transfers refresh, and the Active page
  reads the database with a few queries instead of one per finished item.
- Radarr and Sonarr adds remember a category's Put.io folder for 5 minutes, and a kept watch
  file that has not changed is no longer read and hashed on every scan.

### Removed

- The unused legacy notification service (it sent nothing for email and was never called).
  Use `[notifications.smtp]`, hooks or plugins.
### Added

- Crash reports (058): when putio-sync panics it writes a masked report (version, install kind,
  OS, uptime, thread, message, backtrace and the last 50 log lines) to `crash-reports/` next to
  the config, 10 kept. The web UI then says "putio-sync stopped unexpectedly" and shows the
  whole report, with **Report on GitHub** (a prefilled issue you submit yourself), **Copy report**
  and **Dismiss**. A panic the daemon survived (in a task) says "putio-sync hit an internal error"
  instead, and its issue title starts with "Panic:". A run that was killed with no report is
  noted as "stopped without a report".
  `putio-sync crash-report list|show|open` does the same from a terminal, `GET /crash-reports`
  serves it, and the doctor warns about an undismissed crash from the last 7 days. Nothing is
  sent by putio-sync. See "What leaves your machine" in the README.
- Release builds keep symbol names (the snap now strips only debug info) so backtraces are readable.
- New downloads wait while the download folder has less free space than the new
  `[download] min_free_space_mb` (default 5120, 0 turns it off). Running downloads continue,
  a file that would take the space under the minimum waits, downloads resume by themselves,
  and the Status page shows a "Low disk space" notice. It is on the Downloads settings page.
- Doctor's disk check applies the same minimum, counts the whole queue against free space,
  and checks the volume holding the database; its database check now tries a write, so a
  read-only or full database volume is reported.
- The Queue page has `Retry failed (N)` and `Remove failed (N)` buttons, each with a confirm.
- On phones the bottom bar shows Status, Queue, Put.io and Settings plus a More button for the other pages, with 44 px touch targets; the web UI has a skip link, and focus moves to the page after you change page.
- Setup guides in the docs, one per platform: Unraid, TrueNAS SCALE, Raspberry Pi, Docker
  and Compose, macOS, Windows and Linux. Each ends with the same walk-through of the setup
  wizard and the first sync.
- Task guides in the docs for a running setup: connecting Radarr and Sonarr, choosing what
  downloads, watch folders, playing downloads on a TV, Prometheus and Grafana, and
  troubleshooting.
- Switching guides in the docs, from qBittorrent, Transmission and Deluge, and for using
  Put.io next to SABnzbd or NZBGet.
- Links to the guides from the web UI: a Setup guide link in the setup wizard that fits how
  putio-sync was installed, Guide links in Settings (Radarr / Sonarr, Folder rules, Torrent
  watcher, Media server and Network), a Troubleshooting guide link on Doctor and Logs, and a
  Guides group in the command palette. The TrueNAS app now reports itself as TrueNAS, so
  its update card says to update from TrueNAS Apps.

## [0.5.0] - 2026-11-17

### Added

- A command palette in the web UI: Cmd/Ctrl+K (or the search button) finds actions, pages,
  settings, queue items, Put.io files and local files from any page. Picking a file opens
  its folder with the row marked.
- The website and docs in Swedish and Danish, machine-translated and marked as such like the
  other 19 languages.
- A TrueNAS SCALE app for the community catalog (`packaging/truenas/`), ready to submit.
  It runs as the `apps` user (568), with datasets for config, downloads and the watch
  folder, an optional web UI token, and an optional Prometheus metrics port.
- CLI-only builds for Linux, macOS and Windows, published with each release:
  putio-sync-lite (with event hooks) and putio-sync-lite-plugins (hooks and Lua/WASM
  plugins). They have the Put.io file, download, queue, transfer and status commands and
  `doctor`, without the daemon, API, web UI, setup wizard, metrics or archive. Their
  `download` and `files free-space` wait for the hooks and plugins to finish before
  exiting. Build one with `cargo build -p putio-sync-cli --no-default-features
  --features hooks` (add `plugins`, or leave out both).
- Releases also publish each binary as a bare `.xz`, small bsdiff patches from the three
  previous releases, and `SHA256SUMS.minisig`, a minisign signature of `SHA256SUMS` that also
  lists each uncompressed binary's hash. The self-update below downloads these; the existing
  archives and installers keep their names. `make release-patches` builds them locally.
- Update now: a binary downloaded from GitHub updates itself from the What's new page. It
  downloads the small patch from the running version when the release has one, else the
  full binary, checks it against the signed `SHA256SUMS`, replaces the binary and restarts.
  It asks first when transfers are running; they resume after the restart. If the new
  version doesn't start cleanly within 90 seconds, putio-sync puts the old binary and its
  database back, restarts it, and says why. The macOS `.pkg` and Windows setup installs
  download the new installer and open it. Managed installs (snap, Homebrew, Docker and the
  rest) keep showing their own update command.
- Install updates automatically: a binary downloaded from GitHub can install a new release
  on its own (Settings › General › Updates, off by default). It waits until no transfer is
  running, checking every minute, and never installs a version that was rolled back;
  "Update now" still can.
- Releases sign `SHA256SUMS` with the putio-sync release key (key ID 04274C6A5272F89A), and
  self-updates check that signature before trusting any download.

### Fixed

- The Docker image builds again. The `:main` image had stopped updating on November 13,
  when crates started naming their tests in `Cargo.toml`.
- On Windows, a subtitle translated while its item was in the staging folder keeps its
  **translated** label after the item moves into place.
- A debug build of `putio-sync` on Windows no longer crashes with a stack overflow
  (exit code -1073741571) before it runs any command. Release builds weren't affected.
- On Windows, moving the database from its old location no longer fails with "Access is
  denied" when it has to be copied, for example to another drive.
- The listen settings (`[api] bind`, `[metrics] bind`) take interface names with spaces
  and parentheses, as Windows names them (`Ethernet 2:15432`, `vEthernet (WSL):15432`).
  Names were limited to letters, digits, `.`, `_` and `-`, so most Windows interfaces
  couldn't be chosen by name.

## [0.4.0] - 2026-11-12

### Added

- The website's landing page in the same 19 languages as the docs, machine-translated and
  marked as such, with a language menu in the header. Its Docs links open the docs in the
  same language.
- Plugin links: `plugin.toml` can name the plugin's `author` and `license` and link its
  `docs`, `homepage`, `repository` and `issues`. Settings › Plugins shows them on the
  plugin's tab and in the list, and **Needs settings** links to the docs. Links must be
  https (or http to a local address). The bundled plugins set them.
- More plugins: Settings › Plugins lists the plugins in the putio-sync plugin registry, with
  a search, and installs or updates one in a click. Each release's SHA-256 and manifest are
  checked against the registry before anything is written, and a new plugin starts off.
  Turn it off or use your own registry under Plugin registry settings
  (`[plugin_registry]`).
- Registry plugin updates: **Update to** shows what the new version changes (hosts,
  settings, events, sync rules, and files you edited) before it updates, keeps the
  plugin's settings, and puts the old version back if the new one does not load. **Remove**
  deletes a registry plugin and keeps its settings. `putio-sync doctor` warns about a
  plugin the registry withdrew or no longer lists.
- `putio-sync plugins check FOLDER` checks a plugin folder the way Reload plugins does and
  prints each problem (`--json` for scripts); it needs no config or token.

### Fixed

- A plugin's sync rules no longer time out on the first file after a start or a reload. The
  plugin now loads as soon as it starts instead of on that first call, which for a Go
  WebAssembly plugin took longer than the 500 ms limit, so the built-in rule was used and
  the failure counted toward the pause. Until it has loaded, the built-in rules apply.

## [0.3.0] - 2026-11-11

### Added

- putio-sync checks GitHub for a newer release about a minute after it starts and then
  once a day, and the What's new page shows it with its release notes, a link to the
  release, and Check now and Dismiss buttons. The check sends nothing about your install;
  turn it off in Settings › General › Updates (`[updates] check = false`).
- The update notice says how putio-sync was installed (snap, Flatpak, Homebrew, .deb,
  winget, Docker, Unraid, CasaOS or Umbrel) and shows that channel's update command, with a
  Copy button, or its update step. For Docker it names the pull for your image's tag. Set
  `PUTIO_SYNC_INSTALL` when it guesses wrong; `GET /status` reports it as `install_channel`.
- History keeps each finished item's pipeline steps: a downloaded file whose item is still
  kept has a Steps button that opens its timeline, with the state, duration and attempts
  of every step. `[pipeline] history_days` (default 30, set in Settings › Integrations)
  sets how long; the output of the steps is cleared after a day, as before.
- Sign-in options: besides the API token, sign in with a username and password (on the
  sign-in page, or as HTTP basic auth), or with Google, GitHub or Discord. Each provider
  has an allow-list of account names or verified emails. Set them up in the new
  Settings › Sign-in, which shows the redirect URL to register and has Sign out
  everywhere. Browsers stay signed in with an HttpOnly, SameSite=Strict cookie for
  `session_hours` (default a week); writes also need a CSRF header. Passwords are stored
  as argon2id hashes, client secrets are masked, failed sign-ins count toward the lockout,
  and the doctor reports a provider that is on but incomplete. The token, Tailscale
  sign-in and the Radarr/Sonarr and Transmission APIs work as before.
- Email notifications: `[notifications.smtp]` sends the events you choose as plain-text
  email through your mail server, over STARTTLS (the default, never falling back to plain
  text), TLS or, for a relay on your LAN, no encryption and no login. Repeats of one kind
  are grouped into a summary like the notifier plugins do. The password is masked like
  other secrets.
- Two new events: `transfer.stuck`, once when a Put.io transfer stalls, and
  `doctor.problem`, once when a doctor check becomes a problem. Event hooks and Lua and
  WebAssembly plugins get them, and the bundled ntfy, Discord, Telegram and Pushover
  notifiers send both by default.
- Settings › Notifications: email settings with a test button, and the bundled notifier
  plugins on one page, each with its state, settings at a glance, events and a test
  button. It replaces the notifications card in Settings › General.
- Plugin workbench in Settings › Plugins: make a Lua plugin from a starter (webhook
  notifier, store counter, tick poller), edit its `plugin.toml` and `main.lua` with line
  numbers, check and save them (the old files kept as `.bak`) and reload only that plugin.
  Bundled plugins can be copied to edit; WebAssembly plugins show their manifest and can be
  replaced. A Run panel calls `on_event` with a sample of any event, `on_tick`, `health`, a
  settings action or a sync rule, for Lua and WebAssembly plugins, and shows the result or
  the error with its line, time, memory, log lines, HTTP requests (secrets masked) and the
  store before and after. Runs are dry by default: requests are recorded, not sent, and the
  store is a scratch copy. The last 20 runs can be run again. Editing is off until
  `plugin_editor = true` or **Edit plugins here**.
- A "Writing and debugging plugins" guide in the docs, and three starter plugins with a
  README each in `examples/plugins/`. The Plugins page, the workbench and the hooks card
  link to the matching docs pages.
- The Unraid container menu has Read Me First (the Docker and Unraid docs page), Project
  Page, Support (the docs) and More Info links. The README links the Snap Store and has
  macOS and Windows install rows and badges.

### Changed

- The web UI, CLI and doctor no longer assume putio-sync runs on a NAS. The Active
  page's stages are Put.io, Local and Processing, and the switch is now **Pause local
  downloads**. The `nas` stage and `nas_paused` names in the API and metrics are unchanged.

### Fixed

- The Docker image reported version 0.0.1 in the status page, `--version` and the logs.
  It now reports the real version.
- The Windows downloads and installers include the Visual C++ runtime, so putio-sync
  starts on a Windows that doesn't have the Visual C++ Redistributable installed.

## [0.2.2] - 2026-11-10

### Added

- A project website at <https://devclinton.github.io/putio-sync/>: a landing page with
  install steps for every platform and screenshots, and the docs as a searchable book
  built from the repository's Markdown. It loads nothing from other sites. The snap,
  Unraid, Umbrel and CasaOS listings link to it.
- The docs on the website in 19 more languages, machine-translated and marked as such,
  with a language picker in the menu bar.
- Stream mode: `[download] mode = "stream"`, or `mode` on a folder rule, keeps media on
  Put.io instead of downloading it, and the media server's Put.io root plays it from
  there. New videos that aren't MP4 get an MP4 version requested from Put.io
  (`stream_mp4`, on by default). Radarr/Sonarr items still download. Settings ›
  Downloads has the mode and warns, with a fix button, when the media server or its
  Put.io root is off; the rule editor and preview show the mode. The
  `putio_sync_stream_mp4_requests_total` metric counts MP4 requests.
- Organise TV shows on Put.io: with `[organise] tv = true`, streamed episodes are planned
  to move into `TV Shows/Show/Season NN/` as `Show - S02E05 - Title.mkv`, read from the
  release name. The Put.io page's **Organise** panel lists the moves to apply, undo or
  dismiss, and **Find files** plans moves for files streamed earlier; `apply = "auto"`
  moves at once. A target outside stream mode, a name already taken or a file gone from
  Put.io is refused and shown. Plugins' folder and rename rules can place files instead.
  The name reader was checked against 400 real Sonarr and 400 Radarr imports. `doctor`
  warns when organising is on but nothing is streamed; `putio_sync_organise_moves_total`
  counts the moves.
- Organise movies on Put.io: with `[organise] movies = true`, streamed films are planned
  to move into `Movies/Movie (Year)/Movie (Year).mkv`, read from the release name or, for
  an obfuscated file, its release folder. Parts (`CD2`) and subtitle languages are kept.
  Trailers, featurettes, behind-the-scenes, deleted scenes and interviews go into the
  film's `Trailers`, `Featurettes`… folder, which Plex and Jellyfin read as extras;
  samples are left where they are. Movie moves use the same Organise panel, undo, auto
  mode and plugin rules as TV, with a Kind column. Checked against 400 real Radarr
  imports: 349 get Radarr's title and year, the rest differ only by metadata, and none
  is read as an episode.

- Sync rules for plugins: a plugin can declare `hooks = ["filter", "rename", "folder"]`
  to decide during a sync whether a file is downloaded, streamed or skipped, what it is
  called locally and which folder it goes in. Each call has `hook_timeout_ms` (500 ms by
  default, shown in Settings › Plugins as **Sync rule time limit**); a plugin that
  fails, is slow or answers wrong is passed over and the built-in rule applies, and
  after 3 failures in a row its sync rules rest for 5 minutes. Files a plugin skips are
  never deleted from Put.io, and Radarr/Sonarr files are left alone. Three working
  examples are in `examples/plugins/`: `min-size-filter`, `clean-names` and
  `tv-folders`. See PLUGINS.md.
- WebAssembly plugins: a plugin with `runtime = "wasm"` in its `plugin.toml` is a
  module built from Rust, Go or another language, with the same events, sync rules,
  settings, actions, store and time and memory limits as Lua. It runs in a sandbox
  (wasmi, about 1.4 MB on the binary) that offers only the plugin API: WASI calls for
  files, sockets or the environment answer "not supported". Examples in Rust
  (`rust-clean-names`) and Go (`go-min-size-filter`) with build steps are in
  `examples/plugins/`.
- File access for plugins: `[permissions.files]` names folders a plugin may read or
  write, fixed or from its settings, and `putio.fs.read/write/list/exists` reach them
  (Lua and WebAssembly alike). Settings › Plugins lists the folders, and turning the
  plugin on approves them, as with hosts; `..` and links cannot lead out.
- Install a plugin from Settings › Plugins or `POST /plugins/install`: from a URL (a
  `.wasm` or a `plugin.toml` with its entry beside it) or from files. It starts off,
  and an existing plugin is replaced only when asked.

### Changed

- The media server's Put.io root no longer needs `putio_folder`: without one it shows
  the folder the sync mirrors.

### Changed

- The state database (queue, history, stats) moves out of the download folder to
  `.putiosync.db` next to the config file: `/config` in Docker, Unraid, TrueNAS, Umbrel
  and CasaOS, `~/.putiosync` otherwise. The first start after the update moves an
  existing `<download folder>/.putiosync.db` there and logs where it went, so changing
  the download folder no longer starts an empty database and SQLite stays off NFS and SMB
  shares. `[database] path` picks another place. `putio-sync doctor` shows the path and
  warns when an old database is left in the download folder.

### Fixed

- The Docker image sets `HOME=/config`, so it no longer logs "Failed to create log
  directory /.putiosync/logs: Permission denied" at every start when run as a user
  other than 99 (`--user`). The Docker Compose, Umbrel and CasaOS listings set it
  too, for 0.2.1. File logs are now kept in `/config/.putiosync/logs`.
- The README, snap description and website give the daemon's idle memory on a NAS as
  about 33 MB; they said 11 MB. The docs site's dark themes have readable link and
  code colors, links in text are underlined, and code blocks can be scrolled from the
  keyboard.
- The Windows install steps no longer say `winget install`: putio-sync isn't in winget
  yet, so they point at the installer and the zip. The winget package ID is now
  `devclinton.putio-sync` and the Flatpak ID `io.github.devclinton.putio-sync`, so
  neither suggests Put.io publishes them.

## [0.2.1] - 2026-11-09

### Fixed

- The Windows, `.deb` and x86_64 Linux downloads build again. Their build failures kept
  0.2.0 from being published, so 0.2.1 is the first release with every download. On
  Windows the disk space metrics now come from the volume holding the download folder.

## [0.2.0] - 2026-11-09

### Added

- The Snap Store description has a short summary of the main features in Spanish,
  Chinese, Hindi, French and Arabic (machine-translated), after the English text.
- Release downloads for every platform, each listed in a `SHA256SUMS` file: standalone
  Linux binaries for x86_64 and arm64 that need no libraries at all (static, web UI built
  in), a macOS (Apple silicon) installer that can start the daemon at login, and Windows
  x64 and arm64 installers that run it in the background at startup or when you sign in
  and add a Start menu link to the web UI. The snap is now built for arm64 too.
- Hardened container images on Docker Hardened Images, with no shell or package manager:
  `ghcr.io/devclinton/putio-sync:dhi-<version>`, `:dhi-ffmpeg-<version>` with ffmpeg for
  subtitles, and `:dev-<version>` / `:dev-ffmpeg-<version>` with a shell for debugging.
  `latest`, `<version>` and `main` stay the Alpine image.
- Home-server app store listings: an Unraid Community Applications template, Umbrel and
  CasaOS packages, and a Docker Compose file for TrueNAS SCALE, Runtipi, Portainer and
  Dockge custom apps (`packaging/STORES.md`). The project is MIT licensed, now with a
  `LICENSE` file.
- The web UI speaks 27 languages. It follows the browser's language, and **Settings ›
  General › Language** picks another for this browser, switching at once without a reload.
  Arabic and Hebrew read right to left. The translations are machine-made; names, paths,
  logs and daemon messages stay as they are.

- Subtitle source modes and OpenSubtitles matching. Choose per category or language whether
  subtitles are downloaded only, downloaded then transcribed if missing (the default,
  unchanged), transcribed only, or both (the transcription is saved as `Movie.en.whisper.srt`
  beside the downloaded `Movie.en.srt`). With your own OpenSubtitles API key, what Put.io
  lacks is looked up by the file's fingerprint, then by the IMDb or TMDb id Radarr or Sonarr
  recorded, then by the title in the file name. Each match is scored and one under the
  threshold (`min_confidence`, default 65) is not saved; the step shows the score or how close
  the best match came. Set it in **Settings › Downloads › Subtitles**, which also has a
  **Test OpenSubtitles** button. New metrics: `putio_sync_subtitles_skipped_total` and
  `putio_sync_opensubtitles_requests_total`.
- Keep folders out of the empty-folder cleanup. **Keep folder** on a folder's rule card on
  the Put.io page (or **Keep out of cleanup** in the rule editor, `keep = true` in a
  folder rule) keeps it and everything below it; **Keep patterns** in Settings › Put.io ›
  Put.io cleanup (`[cleanup] keep_patterns`) keep every folder whose name or path matches,
  in the Only / Never download pattern language. The daily run, **Remove empty folders**
  and the doctor all leave kept folders alone. The preview now lists the empty folders it
  keeps and why (protected, too new, a rule or a pattern), and so does
  `putio-sync files clean-empty --dry-run`.
- Subtitle translation. When a wanted language has no subtitle, the new Translating stage
  makes one from a subtitle the video already has, through a chat model you run (Ollama,
  LM Studio, a hosted API) or your own service that answers now or calls back later at a
  one-time address. Set it up in **Settings › Downloads › Translation**, with a test button
  for each. **Translate** on Local files does it for a video already on the NAS. Timestamps
  are always kept from the source, and an existing subtitle is never overwritten.
- Subtitles. Set the languages you want in **Settings › Downloads › Subtitles** and each
  downloaded video gets `Movie.en.srt` files next to it, from what Put.io has (folder files,
  embedded tracks, OpenSubtitles) and, when you turn it on, from your own Whisper-style
  speech to text server (needs ffmpeg; the Docker image has it). Existing subtitle files are
  never overwritten, a category can be left out, and the Put.io file is kept until the
  Subtitles stage ends (24 hours at most). **Fetch subtitles** on Local files does it for a
  video already on the NAS.
- A processing pipeline. A hook with a `stage` is a step that runs for a download before it
  counts as finished: before the files start (holding the transfer), or on the NAS before
  and after processing. The Active page lists each item's steps and attempts with **Retry**
  and **Skip**; a required step that fails waits for you, an optional one is retried and
  then given up with a warning. Radarr and Sonarr see an item as 99% done until its steps
  pass, and watch-folder downloads are built in a hidden `.putio-sync-staging` folder and
  moved into place with one rename. Settings › Integrations has the steps and a Processing
  pipeline card. With no steps, nothing changes.
- **Media server**: putio-sync can show your downloaded files, and one Put.io folder, to
  TVs, VLC and Kodi on your home network (DLNA / UPnP). Turn it on in **Settings › Media
  server**, choose which folders are shared (Downloads, a category such as `radarr`, a
  watch folder or Put.io) and see whether it is running, the address players use and how many
  streams are playing. Players browse and seek; nothing can be changed or deleted from them.
  Run Docker with host networking so players can find it (see INSTALLATION.md).
- Plugins have their own page, **Settings › Plugins**. Each plugin that is on has a tab
  with its settings, buttons, test event and last run, marked **!** when it is broken,
  waits for approval or needs settings. Plugins that are off are one short list with
  **Enable**, which names the hosts the plugin will contact and turns it on once you
  approve them; **Disable** on a tab puts it back in the list with its settings kept.
  Old links to the plugins card, and the doctor's plugin hints, open the new page;
  unsaved edits now survive **Reload plugins**.
- A plugin sign-in code (Sign in with Plex) shows a **Copy** button and **Copy and open
  plex.tv/link**, which copies the code and opens the page where you enter it. The link stays
  while the page waits for the sign-in. Over plain http, where the browser can't copy, the
  code is selected for you to copy by hand.
- Radarr/Sonarr **Set up** now does the whole setup: after the download client it finds
  where the app sees putio-sync's download folder and proposes the Remote Path Mapping to
  create, change or remove, which it makes once you confirm and then checks again. It also
  shows Completed Download Handling and Import Extra Files (with `srt`) as recommendations,
  each with **Turn on**. Every saved application with a key has **Set up**, and running it
  again fixes drift without making duplicates. `putio_sync_arr_path_mapping_total` counts
  the mappings it changes.
- A **Logs** page in the web UI shows the daemon's recent log lines, kept in memory
  (`[logging] buffer_lines`, 2,000 by default, also under **Settings › Advanced › Logging**).
  Filter by level, module and text; follow new lines live with Pause and Resume; copy
  or download what is shown; and follow a `file_id`, transfer, hook, plugin or verify
  run to its page. The page can also turn up the level, for everything or one module,
  for 30 minutes or until restart, without touching the config file. Tokens, the
  Put.io app secret, webhook and hook URLs, hook headers, plugin secrets and
  `Authorization` values are masked before a line is kept. The doctor warns while
  debug or trace is on, and `putio_sync_log_lines_dropped_total` counts lines that
  left memory unseen.
- The Put.io app ID that turns on linking with a code at put.io/link can be
  entered in the web wizard's **Connect Put.io** step and in a new
  **Settings › Put.io › Put.io** card, with the register link beside it. Saving it turns
  the link on without a restart. Settings shows where the ID in use comes from
  (this setting, `PUTIO_SYNC_APP_ID` or the build) and is read-only while the
  environment variable sets it. `PUTIO_SYNC_APP_ID` now overrides
  `[putio] app_id`, as other environment variables override the config, and an
  app ID that isn't a number is refused.
- Download verification: each download is checked against Put.io's CRC32 (or
  its size where Put.io has none) before it gets its real name. The CRC32 is
  worked out while the file streams, so it is not read twice. A file that does
  not match is downloaded again up to `verify_max_redownloads` times (default 2),
  then fails with reason `integrity` and is never deleted from Put.io.
  **Verify everything** on the History page checks files already downloaded at
  `verify_read_limit_mb_per_sec`, can be paused and stopped, waits while the
  bandwidth schedule pauses downloads, and queues mismatches to be downloaded
  over (or only reports them). Local files can verify ticked files and folders.
  History shows how each download was checked, the Queue and Active pages show
  **Verifying**, the doctor gains a **Download verification** check, and there
  are new events (`verify.passed`, `verify.failed`, `verify.redownload`; the
  schema version stays 1), `putio_sync_verify_*` metrics, `/verify` routes and
  four settings under Settings › Download.
- Media server refresh: bundled Plex, Jellyfin and Emby plugins (off until
  turned on) ask the server to rescan just the folder of each finished download,
  grouped per folder over a short window, so new episodes and movies show up
  within seconds. Plex signs in with a code at plex.tv/link instead of a pasted
  token; Settings loads the servers and libraries to pick from, and path rules
  map the download folder to the path the media server sees. The doctor checks
  the server, the token and the path rules; tokens are never logged. For plugin
  authors: settings action buttons, fields with choices, a `path_map` field
  type, `tick_seconds`, a `health()` check, `putio.path`, `putio.download_dir`
  and `putio.metrics.count` (`putio_sync_plugin_counter_total`).
- Lua plugins: small sandboxed Lua scripts in a plugins folder (default
  `plugins` next to the config file), each with a `plugin.toml` manifest that
  names its events, permissions and config fields. Plugins run on the same
  events as hooks, under a time and memory limit per call, without `os`, `io`
  or `require`; a failing or slow plugin never holds up a sync. They may only
  call the hosts they declare and you approve, and keep a small key-value
  store. Secrets are masked and never logged. `[[plugins]]` entries turn them
  on and hold their settings. Bundled ntfy, Discord, Telegram and Pushover
  notifiers (off until turned on) send the first event of a kind at once and
  group later repeats into one summary. Settings › Plugins lists them with
  their state and the hosts they contact, edits their settings, approves
  hosts on save, sends a test event and reloads the folder without a restart
  (`GET /plugins`, `POST /plugins/test`, `POST /plugins/reload`,
  `/settings/plugins`). New event type `plugin.test`, a doctor check, Plugins,
  and metrics `putio_sync_plugin_runs_total`,
  `putio_sync_plugin_run_duration_seconds` and
  `putio_sync_plugin_events_dropped_total`. See `PLUGINS.md` (feature 028).
- Event hooks: `[[hooks]]` entries run a command or call a webhook when a
  download finishes or fails, a Put.io transfer is added, finishes or fails, a
  sync run ends, or Put.io storage runs low. The event goes as JSON (stdin for
  a command, the POST body for a webhook) in a versioned schema documented in
  `EVENTS.md` and served at `GET /events/schema`. Per hook: event filters,
  headers or env, and a timeout. Hooks never hold up a sync; webhooks are
  retried on errors, and output is logged. Settings › Event hooks edits them
  with **Send test event** (`GET /hooks`, `POST /hooks/test`). Header and env
  values are masked and webhook URLs cut down everywhere they are shown or
  logged. New metrics `putio_sync_events_total`,
  `putio_sync_hook_runs_total`, `putio_sync_hook_run_duration_seconds` and
  `putio_sync_hook_events_dropped_total`, and a doctor check, Event hooks
  (feature 027).
- Bandwidth schedules: `[[download.bandwidth_schedule]]` entries set the
  download limit by time of day and day of week (`days`, `start`, `end`,
  `limit` as bytes per second, `"unlimited"` or `"paused"`), in the daemon's
  local time; the first matching entry wins and an end before the start runs
  past midnight. The Status page has a Bandwidth card with the limit in force,
  why, the next change and the daemon's time, and **Pause 1 h**, **Slow 1 h**
  (`slow_limit_bytes_per_sec`, default 1 MiB/s) and **Resume schedule**, which
  survive a restart (`GET /bandwidth`, `PUT`/`DELETE /bandwidth/override`).
  Settings › Download has a schedule editor. Mistakes are refused with the
  entry and field named; overlaps, a schedule paused all week and limits under
  64 KiB/s are warned about. New gauges
  `putio_sync_download_bandwidth_limit_bytes_per_second` and
  `putio_sync_download_bandwidth_override`, and a doctor check, Bandwidth
  limit (feature 032).

- Only download and Never download patterns in folder rules (`include` and
  `exclude`), with AND, OR and NOT: `*.mkv OR *.mp4 -sample`, `*.{mkv,mp4}`,
  `*.mkv,*.mp4`, and `Sample/*` matched against the path from the Put.io root.
  The language is the one of the web UI's filter boxes, which now also take a
  comma as OR, `{a,b}` and paths. The Put.io page's rule card shows both and
  where they come from, the editor sets or clears them, file badges follow
  them, and Preview lists the files that would download. Settings › Download
  has **Preview patterns** for the account-wide values. A pattern with an
  unclosed quote or brace is refused when saved and when the config loads;
  Settings and the doctor's Config check warn about a stray OR, literal
  brackets, and a delete-blocked rule with an Only download pattern (feature
  020).
- Listen addresses and interfaces. `[api] bind` and `[metrics] bind` take one
  address or a list, each `ip:port`, `[ipv6]:port`, an interface name such as
  `eth0:15432` (every address the interface has, followed as it changes) or
  `tailnet:15432` (this machine's Tailscale address). An entry without an
  address waits and is checked again; nothing ever falls back to all
  addresses. `PUTIO_SYNC_API_BIND` and `PUTIO_SYNC_METRICS_BIND` take a
  comma-separated list. `tailnet_only` now means `tailnet:<port>` and keeps
  waiting for Tailscale instead of giving up after 5 minutes. `GET /listen`
  shows each entry and what it listens on now; `/settings/network` saves both
  lists, refusing a list with nothing to listen on, and
  `/settings/network/check` says whether the page you are on would still reach
  putio-sync. Settings has a Network group with both lists and what
  putio-sync listens on now, and asks before saving a list that would cut the
  page off. The doctor's new "Listening addresses" check warns about entries
  with no address and about Tailscale sign-in with the API on loopback.
  `server` now listens on the configured addresses (tailnet-only included)
  when no flag is given; `--bind` (an IP, interface or `tailnet`) replaces the
  list and `--port` sets the port of every entry. The Tailscale card and the
  Radarr/Sonarr host report the port actually listened on (feature 037).
- Tailscale awareness. Settings has a Tailscale card: whether Tailscale is on
  this machine (through tailscaled's socket, or the `tailscale` CLI), the
  MagicDNS name, the tailnet addresses, the HTTPS address from
  `tailscale serve`, and hints when something is missing. Opt-in sign-in
  with Tailscale identity (`[tailscale] identity_sign_in`, off by default):
  users on the allow-list (`allowed_users`; the card has a button to add this
  machine's owner) open the UI without the API token, through
  `tailscale serve` or straight over the tailnet, and the top bar shows who
  they are; everybody else still needs the token, and tagged
  devices and Funnel never get in this way. Opt-in `tailnet_only` makes the
  daemon listen on the tailnet IPv4 address instead of `[api] bind`, waiting
  for Tailscale when it starts later, and never falling back to the LAN;
  Radarr/Sonarr setup then offers the tailnet address first. Works
  with Tailscale in a sidecar container when its socket is mounted. Also
  `GET /tailscale`, a `tailscale` doctor check, and
  `putio_sync_tailscale_identity_total` in `/metrics` (feature 036).
- Put.io storage management. The Put.io page opens with a storage card: used,
  free and total space, the biggest top-level items, and the latest free-up
  runs with the files each one deleted. Below a warning level of free space
  (10% by default) the card, the Status page and the doctor warn. **Free up
  space** previews the oldest files that are already downloaded, with a local
  copy of the same size, and are not queued, shared or part of an unfinished
  transfer, until a target (20% free by default) is reached; only after you
  confirm are exactly those files deleted, each checked again first. Deleted
  files show in History. An opt-in daily run (`[storage] auto_free`, off by
  default) does the same at `run_at` when free space is below the warning
  level. Also `putio-sync files free-space [--dry-run] [-y]`, a Storage card
  in Settings, storage gauges and free-up counters in `/metrics`, and new API
  routes under `/putio/storage` (feature 033).
- A What's new panel in the web UI. After an upgrade, the first page opened
  lists the changelog entries the new build added; closing it marks them seen
  for every browser. The whole changelog, built into the binary, is on a
  What's new page linked from the version on the Status page. A new install
  shows no panel. New API routes: `GET /whats-new` and
  `POST /whats-new/seen` (feature 017).
- A configuration assistant on the Settings page. Each card previews what a
  save would change (old and new value, and whether it applies now or needs a
  restart) or why it would be refused; a preview never writes the config file.
  Each field says what it affects. Risky combinations are flagged in the
  preview, in a banner at the top of Settings and in the doctor's config
  check: for example deleting from Put.io after download into a temporary
  folder or a container layer, a watch folder inside the download folder, or a
  cleanup with no minimum age. A Defaults button fills a card with its
  defaults without saving (the download folder is kept). Backup and restore
  exports the settings as a TOML file and imports one over the current
  settings, with a preview first; the file never holds credentials or the
  Radarr/Sonarr section, and an imported file's credentials are ignored. New
  API routes: `POST /settings/{group}/preview`, `GET /settings/assistant`,
  `GET /settings/export` and `POST /settings/import` (feature 015).
- A first-run setup wizard. A daemon with no config, no Put.io token, a
  rejected token or an unusable download folder no longer exits: it stays up
  in setup mode, prints a one-time setup code to its console (`docker logs`,
  `snap logs`), and the web UI walks through connecting Put.io (device link at
  put.io/link, or paste a token), choosing and checking the download folder
  (free space, writable), choosing what to download (a preset for the whole
  account plus one per top-level folder), optional extras (watch folder,
  Radarr/Sonarr, metrics) and a dry run of what would be downloaded. "Start
  syncing" writes the config once, creates the API token and starts syncing
  without a restart. `putio-sync setup` runs the same steps in a terminal,
  with flags for headless installs. New settings: `[putio] app_id` and
  `[download] preset` (feature 013).
- The Put.io, Transfers and Local files pages can be filtered and sorted. The
  filter takes wildcards and AND, OR and NOT: `-*photoshop* *exe*` shows names
  containing "exe" but not "photoshop", `*.mkv OR *.mp4 -sample` shows mkv or
  mp4 files that aren't samples, and a plain word matches anywhere in the name.
  Click a column heading (or use the Sort menu at phone width) to sort; folders
  stay first. The filter and sort stay in the page address, so a reload keeps
  them. Select all now takes only the rows the filter shows, and Local files
  gets row checkboxes with a bulk Delete (feature 045).
- An Active page listing every transfer on its way to the NAS, once each, in
  its Put.io or NAS stage, with counts by state that filter the list. The
  Status page's Active transfers card summarises it, and the
  `putio_sync_pipeline_items` metric counts items by stage and state
  (feature 039).
- Pause and resume on the Active page, one item or a selection at a time. Pausing a
  transfer that is still on Put.io puts it **On hold**: Put.io keeps downloading it
  (Put.io has no pause), nothing is sent to Put.io, and its files are queued paused when
  they arrive. Radarr and Sonarr see a paused item as stopped, not failed. Rows on the
  Active page link to their Transfers and Queue rows, and the Queue page can be filtered
  to one transfer, folder or file and pauses and resumes single files (feature 039).
- A **Pause NAS downloads** switch on the Active and Queue pages (and
  `putio-sync queue pause` / `queue resume` with no file ids) stops every running NAS
  download and starts none until it is turned off. It survives a restart, a banner
  shows on the Active, Queue and Status pages while it is on, and `putio_sync_nas_downloads_paused` reports it (feature 039).
- A **Recently finished** list on the Active page shows items that left the pipeline in the
  last `[transfers] finished_retention_hours` (24 by default), done or failed with the
  reason, and how long each spent on Put.io, waiting for sync and on the NAS (feature 039).
- A Local files page in the web UI lists the download folder (with its
  `radarr/` and `sonarr/` folders) and each watch folder when watching is on,
  with sizes and times, and marks partial `.downloading` files and rejected
  watch files. Files and folders can be deleted (after a confirmation that
  shows a folder's size) or renamed, and a `.rejected` watch file can be
  re-checked: it gets its name back and the watcher checks it again on its
  next scan. A partial that is still downloading can't be deleted. This
  replaces the old `/local/files` API routes, whose path check could be
  passed with `..`; every path now stays inside its folder, and symlinks are
  not followed out of it (feature 044).
- Fake releases are caught before they reach Put.io. When Radarr or Sonarr
  sends a .torrent (or an indexer URL) that has no video file of at least
  50 MB, such as an `.exe` or a password-protected `.7z`, it's listed as failed
  with the reason and blocklisted, with no Put.io transfer created. Configure it
  under `[precheck]` (`enabled`, `dry_run`, `min_size_mb`, `allow_archives`, and
  per-category or per-watch-folder overrides). Magnet links are checked by
  looking their .torrent up in a public cache (itorrents.net by default; only
  the info hash is sent, and `magnet_lookup = false` turns it off). A magnet
  that isn't found goes to Put.io, and its files are checked there before
  any reach the NAS: a fake is deleted from Put.io and fails with "(checked
  on Put.io)". Watch-folder `.torrent` and `.magnet` files are checked the
  same way: a fake isn't uploaded and is renamed `<file>.rejected`. The Stats
  page shows how many releases were rejected and the bytes kept off the NAS,
  split by where they were checked and why, and how many magnets were found in
  a cache or sent to Put.io, with the fakes among those. History lists the
  rejected releases with the reason. A release the check missed can be
  flagged fake from the Put.io, Queue or History pages, with a note. For a
  Radarr or Sonarr item, the flag can also fail it and blocklist it. A wrong
  rejection can be marked not fake, and any flag can be undone. The Stats page
  sums up the reports and downloads them as CSV or JSON, with the file types,
  sizes and tracker host but never a link or key. Settings → Release check
  edits all of this and shows, for each category and watch folder, the
  settings and wanted file types it ends up with. Release records older than
  400 days are pruned daily (feature 042).
- A magnet link that no cache knows yet is held instead of going straight to
  Put.io. Sonarr or Radarr sees it as queued, and the Queue page lists it under
  "Waiting for a file list". The cache is asked again every 30 s for up to
  5 minutes. If the file list turns up it's checked like a .torrent, so a fake
  never reaches Put.io. If it doesn't, the magnet goes to Put.io and is checked
  there as before. The first ask now waits 3 s instead of up to 10 s. Set
  `hold_magnet_secs = 0` under `[precheck]` to turn holding off
  (`hold_retry_secs` and `first_lookup_secs` set the other two times; all
  three are on the Settings page's Release check card). A `.magnet` file in a
  watch folder is held the same way and stays in the folder; deleting it ends
  the hold. The Stats page's "Held magnets" tile shows how holds ended and how
  long the found ones took (feature 043).
- Metrics for putio-sync's own CPU, memory, threads, open files and disk I/O
  (`putio_sync_process_*`, Linux and Docker only), and
  `putio_sync_sync_in_progress`, which is 1 while a sync runs (feature 041).
- A Grafana dashboard for those figures,
  `packaging/grafana/putio-sync-resources.json` (`putio-sync resources`): CPU,
  memory, threads, open files against the limit, disk read and write and uptime,
  with restarts and new builds marked, next to downloads and syncs. Import it and
  pick your Prometheus data source; see README → Grafana dashboard (feature 041).
- `putio-sync archive` keeps a copy of your history outside Prometheus:
  `archive metrics` saves each day's 5-minute CPU, memory and activity figures
  as an OpenMetrics file, `archive db` saves a compressed copy of the database,
  and `archive summary` writes daily and monthly usage CSVs. Files go in
  `<config dir>/archive`; `scripts/archive/unraid-user-script.sh` runs them on a
  schedule. See README → Long-term archive (feature 041).
- A choice for files already on disk, `[download] on_existing`: resume
  (the default) continues partial files and skips complete ones, checked
  against Put.io's CRC32; overwrite replaces the old file once the new copy
  is complete; keep both saves the new file as `name (1).ext`. Set it in
  Settings, per folder rule, or with `--on-existing`. History shows the
  outcome and where the file was saved (feature 040).
- Radarr and Sonarr can be set up from Settings → Radarr / Sonarr without
  editing the config or restarting. "Set up automatically" finds them, then
  adds or updates putio-sync's download client inside each app, testing it
  first so a failure leaves nothing behind. The download client and the
  applications are now forms (Add, Edit, Test, Delete). The category for
  blocklisting is read from each app, and Test checks that the app can see the
  download folder, with help for path mappings. Item counts and last contact
  moved to a Radarr / Sonarr card on the Status page (feature 018).
- A Doctor page that checks the Put.io account and the sync setup: sign-in,
  storage, failed or stalled transfers, empty folders, duplicate files and
  leftover .torrent files, with one-click fixes (feature 010).
- Per-folder download rules: a folder and everything below it can use a type
  preset (video, audio, ebooks, no binaries, everything, or your own), extra
  allowed or blocked extensions, skip, and delete settings. Set and preview
  them from the Put.io and Settings pages (feature 009).
- Radarr and Sonarr can add putio-sync as a Transmission download client.
  Items go through Put.io to `<target>/<category>/`, and failed releases can be
  blocklisted in Radarr or Sonarr. Set it up under Settings → Radarr / Sonarr
  (feature 011).
- A redesigned web UI with light and dark modes, seven accent colours, a
  sidebar on desktop and a tab bar on phones (feature 012).
- Snap package with the daemon as a system service, published to the edge
  channel from main.
- Multi-select and bulk actions on the Put.io and Transfers pages (feature 008).
- Stalled Put.io transfers are flagged, with Re-add and Copy magnet actions
  (feature 007).
- A Stats page with bandwidth over time, a download heatmap, file types and
  sources (feature 006).
- Empty Put.io folders can be removed on demand, with a dry run, or daily.
  The daily run is off by default (feature 005).
- A web UI served by the daemon on port 15432: status, queue, Put.io files and
  transfers, history and settings, signed in with an API token (feature 004).
- Prometheus metrics on port 9742, with alerts and a Grafana dashboard, and a
  log level that can be changed while running (feature 003).
- `CHANGELOG.md`, shipped with every build.

### Fixed

- When a pipeline stage had parallel branches (such as one subtitle translation per
  language), a branch could stop before it started with "database is locked" and leave
  the item waiting for the operator; branches now wait their turn for the database.
- A command hook whose script had just been written could fail to start on Linux
  with "text file busy"; the start is now retried briefly.
- `cargo build --release` (and so `make ci`) failed on macOS after the October
  2026 Command Line Tools update: the stripped `sqlx` proc macro would not load.
  Proc macros and build scripts are no longer stripped; shipped binaries still
  are.
- The Homebrew formula workflow is valid YAML again, so GitHub no longer reports
  it as a failed run on every push. It still runs only when a release is
  published or when started by hand.
- The word "null" showed on the page in History › Verification, Settings ›
  Tailscale › This machine and the Put.io storage card, and could show in the
  Settings › Network list, the Radarr/Sonarr setup plan and test result, and
  the setup wizard's dry run. These parts now leave out what isn't there.
- A test now covers a **Verify everything** run waiting while the bandwidth
  schedule pauses downloads, and carrying on when it resumes (feature 034).
- A hooks test that timed the first run against 2 s failed now and then under
  a full CI run; it now allows 4 s (feature 027).
- Without a Put.io app ID, the setup wizard and `putio-sync setup` used to
  drop the put.io/link option with no word why. They now say the device link
  is off and how to turn it on (register an app at app.put.io/oauth and set
  `[putio] app_id` or `PUTIO_SYNC_APP_ID`), and so does the doctor when the
  sign-in fails. Its sign-in hint now points at `putio-sync setup`, since
  `putio-sync login` needs an app of your own too.
- `putio-sync setup` no longer shows the Put.io token as you type or paste it
  in a terminal. `putio-sync login` no longer writes the token exchange
  response (which holds the access token) to the debug log or to an error, and
  a failed request no longer shows the URL carrying the client secret.

- `GET /local/workers` reported each worker's share of the bandwidth limit;
  `total_bandwidth_limit_bps` is now the limit in force (null when unlimited,
  0 while paused) and the per-worker value is null (feature 032).

- `[download] whitelist_patterns` and `blacklist_patterns` (Only download and
  Never download in Settings) were saved but never applied.
- A fake release rejected right after Radarr or Sonarr grabbed it is now
  blocklisted. Before, putio-sync asked before the *arr had listed the item in
  its queue, gave up, and left it stuck as "downloading" with no new search.
  It now looks again for up to 10 minutes.
- The Radarr / Sonarr settings card no longer shows a stray "null" under its
  title.
- The Local files page no longer deletes or renames putio-sync's own database
  (`.putiosync.db` and its `-wal`, `-shm` and `-journal` files) when it sits in
  the download folder; they show as in use, like a partial that's downloading.
- `resume_enabled = false` and `--no-resume` now start partial downloads
  over; before, they did nothing. `--skip-existing` now works in daemon mode
  (feature 040).
- Radarr 6 can now connect to the download client. Radarr 6 opens the
  Transmission handshake with a GET, which putio-sync refused, so its Test
  failed with "Authentication Failure".
- Empty-folder cleanup now removes nested empty folders on Put.io. Put.io
  marks folders only by their type, so every folder was read as a file and
  kept. The doctor's empty-folder and duplicate checks and recursive delete
  had the same problem.
- Interrupted downloads resume, download settings from the config are
  honoured, and failed transfers can be retried (feature 004).
- Problems seen in the live NAS logs (feature 002).
- The Docker image builds again with the Radarr/Sonarr and doctor crates.

### Changed

- The README opens with a short overview, highlights, an install table and a Docker
  Compose quick start; the full manual follows.
- HTTPS uses rustls instead of the system's OpenSSL, with Mozilla's root certificates built
  in plus the system's own store, so a self-signed or company CA you trust still works.
- The edge snap is no longer rebuilt on every push to main; it is published when a
  maintainer runs the snap workflow, so it can trail main by a few commits. The `:main`
  Docker image is rebuilt only when code or the Dockerfile changes, not for docs-only
  commits.
- **Pause all** and **Resume all** on the Queue page are replaced by the Pause NAS
  downloads switch, and `POST /local/queue/pause` and `/resume` now turn that switch on
  and off instead of changing every row. Upgrade note: rows paused by the old Pause all
  stay paused after the upgrade, so resume them once from the Queue page. The pipeline
  adds the `pipeline_holds`, `pipeline_finished` and `daemon_flags` tables, created on
  start, and `GET /status` and `GET /local/queue` gain `nas_paused` (feature 039).
- Settings is split into seven sections (General, Put.io, Downloads, Rules and
  filters, Integrations, Network and access, Advanced), shown as a side list on
  a wide screen and a row of buttons on a phone, each with a line of help. Each
  section has its own address (`#/settings/downloads`), and
  `?field=download.verify` jumps to one setting and highlights it. A search box
  finds a setting by its label or help. A section shows *unsaved* while one of
  its cards has unsaved changes and a count of its problems, and the browser
  asks before closing the tab with unsaved changes. Rarely changed fields are
  hidden until **Show advanced** is on for that section. The Download group is
  shown as four cards (Downloads, Bandwidth, Verification, File filters). The
  warnings banner, the doctor, What's new, the History and Status pages and
  folder rules link straight to the setting, and the docs and messages name
  settings as "Settings › Section › Card".

- The CLI's `--filter` (`list`, `download`, `delete`, `queue add`) now takes
  the folder-rule pattern language instead of a single glob, so
  `--filter "*.mkv,*.mp4"` (the README's own example) matches either, case
  never matters, `-*sample*` leaves files out, and a word without `*` matches
  anywhere in the name. An unclosed quote or brace now stops the command
  instead of matching nothing (feature 020).
- A resumed download is checked by reading back only the part already on disk,
  then hashing the rest as it streams, instead of reading the whole file again
  after the download; `verify.passed` now comes just before `download.finished`.
- `bandwidth_limit_bytes_per_sec` is now the total for all downloads, shared
  by the workers, and a change applies to running downloads within about a
  second instead of from the next file. `bandwidth_limit_bytes_per_sec = 0` is
  refused; leave it out for unlimited. `download --bandwidth-limit` holds its
  limit for the run and ignores the schedule (feature 032).

- Only download and Never download now apply: files that don't match
  `whitelist_patterns`, or match `blacklist_patterns`, are blocked like a
  blocked type, logged with the pattern, listed under Recently blocked and
  deleted from Put.io under a rule with `delete_blocked`. Check a value you set
  before with **Preview patterns** in Settings › Download.
- `skip_existing` is replaced by `on_existing` and still read (`true` is
  resume, `false` overwrite). A file of the same size but a different
  checksum is no longer treated as downloaded (feature 040).
- The snap stores its config in `/var/snap/putio-sync/common/config.toml`,
  shared by the CLI (run with `sudo`) and the daemon. The armhf snap is no
  longer built.
