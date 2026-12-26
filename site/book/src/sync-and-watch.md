## Running Periodic Sync and Watch Simultaneously

You can run both periodic downloads and torrent watching at the same time using multiple terminal sessions, systemd services, or Docker containers. Here are several approaches:

### Method 1: Unified Daemon Command (Recommended)

Use the `daemon` command, which runs download sync and torrent watching in a single process:

```bash
# Run both download sync and torrent watching together
putio-sync daemon --download-interval 300 --watch-interval 60 --watch ~/Downloads/torrents --skip-existing

# Sync only: leave watch.paths empty in config.toml and pass no --watch
putio-sync daemon --download-interval 300 --skip-existing

# Watch several folders for .torrent and .magnet files
putio-sync daemon --watch-interval 60 --watch ~/Downloads/torrents ~/Watch/putio
```

Everything else is set in `config.toml` (see Method 3): `download.delete_after_download`,
`download.whitelist_patterns` / `download.blacklist_patterns` or `[[download.rules]]` for
filtering, `watch.archive_directory` to move torrent/magnet files after processing, and
`watch.delete_after_upload = true` to delete them.

> **Daemon flag support:** `--download-interval` sets how often Put.io is synced and
> `--watch-interval` how often watch folders are scanned. Without a flag they follow
> `sync.interval_secs` (default 300, at least 10) and `watch.refresh_cycle` (default 60)
> in the config file, and a change to either, by hand or in Settings, applies within
> seconds; a flag pins its interval for the run. `--on-existing` and `--skip-existing` apply. `--filter`, `--delete-after`, `--delete-empty-folders`,
> `--watch-only`, `--download-only`, `--archive-dir` and `--delete-torrents` are deprecated:
> they are hidden from `--help`, still accepted so old scripts run, and ignored with a
> warning at startup that names the `config.toml` key to use
> (`watch.archive_directory`, `watch.delete_after_upload`, `download.delete_after_download`). The effective settings
> are logged after the config loads, under `Daemon configuration:`.
>
> Watch files that were already uploaded (for example after a restart) get the configured
> post-upload action instead of staying in the watch folder. Scans with nothing to do log
> at `debug`, so an idle daemon is quiet at `info`.

**Improved Daemon Logging**: The daemon now provides clear, structured logs:
```bash
# Download activity
🔽 Starting download: Movie.mkv (1.2 GB)
✅ Download completed: Movie.mkv (1.2 GB downloaded)

# Torrent activity  
🔼 Processing new .torrent file: Movie.torrent
✅ Torrent uploaded successfully: Movie (ID: 1234567)

# Magnet file activity
🔼 Processing new .magnet file: Movie.magnet
✅ Magnet link uploaded successfully: Movie (ID: 1234568)

# Delete activity (works for both .torrent and .magnet files)
INFO Deleted uploaded watch file path=/watch/Movie.torrent
INFO Removed already-uploaded watch file path=/watch/Series.magnet

# Periodic health summaries
📊 Download sync completed in 2.1s - found: 3, downloaded: 2, failed: 0, total: 2.1 GB
📊 Daemon Health - Uptime: 2h15m, Downloads: 1/2 active, 3 queued, Watch: 2 dirs, 47 processed

# File cleanup after download
🗑️  Successfully deleted Movie.mkv from Put.io (delete_after_download enabled)
```

#### Live configuration changes

`daemon` and `server` look at `config.toml` every 2 seconds. A hand edit that parses and
passes validation is applied to the running services, the same way a save from the web UI
or the API is; a new `workers` value scales the pool as described below. An edit that
doesn't parse or validate is refused: the running settings stay, the error is logged once,
and the Settings page shows it until the file is fixed.

A few settings are read only at startup: `[database]`, `[precheck]`,
`api.enabled`, `api.url`, `api.listen` and the logging outputs (`file_enabled`,
`file_path`, `console_enabled`, `console_format`, `color`). Under `daemon` the listeners follow the
file: `api.bind`, `tailscale.tailnet_only` and all of `[metrics]` apply live (see
[Listen addresses](web-ui.md#listen-addresses)). A new `[auth] token`, for example from
`putio-sync login`, is used from the next Put.io request; a config without a token keeps
the one in use. `server` keeps the credentials it started with. When a save
or an edit changes one of them, the Settings page lists it under **Restart to apply** until
the next restart. `GET /settings/status` gives the same: `generation`, `source` (`startup`,
`api` or `file`), `applied_at`, `last_error` and `pending_restart`.
[Settings from the UI](web-ui.md#settings-from-the-ui) lists, per group, what applies live.

At startup, `daemon` and `server` (its API and its `--download` thread) give the download
manager every `[download]` setting it has: `target_directory`, `workers`,
`buffer_size_mb`, `bandwidth_limit_bytes_per_sec`, `bandwidth_schedule`,
`slow_limit_bytes_per_sec`, `max_retries`, `retry_initial_delay_secs`, `min_free_space_mb`, `on_existing`, `resume_enabled`, `delete_after_download` and
`blocked_extensions`. The glob `whitelist_patterns` and `blacklist_patterns` apply to the
daemon too. `progress_style`, sorting and `delete_empty_folders` are read by the one-off
`download` command only, and `chunk_size_mb` and `max_concurrent` are ignored everywhere
(Put.io downloads are never chunked; `workers` sets the concurrency). Before this, `daemon` ignored the bandwidth limit and
retry settings and always skipped files that already existed; it now follows
`on_existing` (see [When a file already exists](configuration.md#when-a-file-already-exists)).

#### Stalled transfers

Put.io transfers sometimes stop at 97% or more because no peer has the missing pieces.
Put.io's API gives no access to a transfer's partial data, so putio-sync cannot rescue
what was downloaded; it can tell you which transfers are stuck and restart them.

`daemon` lists the transfers every `stall_check_interval_secs` and remembers when each
`DOWNLOADING` transfer's byte count last changed. One unchanged for
`stall_threshold_hours` is stalled: the Transfers page badges it, `GET /putio/transfers`
adds `stall: {since, seconds, reason}`, and `putio_sync_transfers_stalled` counts it. The
record is in memory, so after a restart the clock starts again. `server` does not check.

```toml
[transfers]
stall_threshold_hours = 6        # no new bytes for this long = stalled
stall_check_interval_secs = 600  # how often the daemon lists transfers
```

**Re-add** usually starts again from 0%. If the swarm still lacks the pieces it will
stall again; **Copy magnet** lets you try the link in another client instead.

#### Active transfers

The **Active** page lists each transfer from the moment Put.io has it until its files are
downloaded, once, in one of two stages. In the **Put.io** stage it is queued, downloading,
stalled, finishing or in error. In the **Local** stage it is waiting for the next sync,
queued, downloading, paused or failed. Counts by state filter the list, and each row links
to its transfer and its queue rows.

- **Pause** on a Local item stops its running files and keeps what they downloaded; **Resume**
  puts them back in the queue in their old place.
- Put.io has no pause, so **Pause** on an item still on Put.io (or waiting for sync) puts
  it **On hold**: Put.io keeps downloading it, nothing is sent to Put.io, and when its
  files arrive they are queued paused. **Resume** releases the hold. A hold is dropped by
  itself when the transfer fails or is removed from Put.io.
- **Pause local downloads** (a switch on the Active and Queue pages, a banner on Status, and
  `putio-sync queue pause` / `queue resume` with no file ids) stops every running local
  download and makes the workers claim nothing until it is turned off. The stopped files go
  back to waiting, not paused; files paused on their own stay paused. The switch survives
  a restart. Radarr and Sonarr see paused items as stopped, not failed.
- **Why it is waiting**: a row that is not downloading says why in one line, on the Active
  and Queue pages, with a link to the setting behind it. The reasons are: a timed pause, a
  bandwidth schedule entry or limit set to paused, the Pause local downloads switch, free
  space under `min_free_space_mb` (or unreadable), a file too big for the space left, every
  worker busy, its own pause or hold, Put.io's queue, and waiting for the next sync. A failed
  row says what failed (network, Put.io error, disk write, full disk, size or checksum) and
  what to do; after a restart it only says it failed. A pending row with a free worker and
  nothing in its way shows no reason. Files a filter, folder rule or the release pre-check
  left out have no row, so the Active page only counts them and links to the rules.
- **Choose files** (on a transfer, an Active item or a queue row) opens the transfer's files
  as a tree with sizes and tick boxes. Ticked files download and the rest stay on Put.io;
  **Only this** and **All but this** do it in one click. The choice is for that transfer
  only and wins over the folder rules and filters for it, so a ticked file downloads even
  if a filter would block it. It is kept in the database: it survives a restart and applies
  to files that sync later, and it is forgotten once the transfer's files are gone from
  Put.io. Saving takes unticked files out of the queue (pending, paused or failed); one that
  is downloading finishes, and one already downloaded stays. **Let the rules decide**
  forgets the choice. On the Transfers page, **Choose files first** shows a `.torrent`'s
  files before it is added; a magnet link or URL has no file list yet, so it is added and
  held, and nothing of it downloads until you choose its files from its row. A choice
  covers what the sync picks up: **Download** on the Put.io page, and Radarr and Sonarr,
  still take every file.
- **Recently finished** lists items that left the list in the last
  `[transfers] finished_retention_hours` (24 by default, 1 to 720): done, or failed for
  good (a Put.io error on a transfer Put.io no longer has, or a transfer whose files were
  all blocked by a rule), with how long it spent on Put.io, waiting for sync and downloading locally.
  The `daemon` fills it; `server` has no pipeline loop, so its list stays empty.

```toml
[transfers]
finished_retention_hours = 24    # how long Recently finished keeps an item
```

#### Worker Scaling

When `workers` is raised through the API, new workers start straight away. When it is
lowered, the excess workers are told to stop:

1. A worker that is downloading finishes its current file, then exits. No download is
   interrupted.
2. Idle workers exit at once. The pool is at the new size once the busy ones finish.
3. Queue order is unchanged; the remaining workers keep taking the highest-priority item.

A partial file, for example one left by a restart, resumes from the bytes already on
disk whenever a worker picks it. It gets no priority boost; move it up the queue to
resume it sooner.

If the process stops mid-download (crash, kill, container restart), its queue row stays
`downloading`. At startup, before any worker starts, `daemon` and `server` put such rows
back to `pending` with their priority and position unchanged, and log
`Requeued interrupted downloads left in downloading state count=N` when there were any.
Paused and failed rows are left alone.

#### Smart Torrent Processing & Deduplication

The daemon includes advanced torrent processing features:

- **Multi-format Support**: Processes both `.torrent` files (binary) and `.magnet` files (text-based magnet links)
- **Checksum-based Deduplication**: Prevents reprocessing identical files using SHA-256 checksums
  - For `.torrent` files: checksums the binary content
  - For `.magnet` files: checksums the magnet link content
- **SQLite Database Tracking**: Maintains persistent record of processed files (when archive/delete not enabled)
- **Post-processing Options**:
  - **Archive**: Move files to a specified directory after successful upload
  - **Delete**: Remove files after successful upload
  - **Keep**: Leave files in place with database tracking (default)

```bash
# Enable database tracking (default when no archive/delete specified)
putio-sync daemon --watch ~/Downloads/torrents
```

```toml
# Archive files after processing (config.toml)
[watch]
archive_directory = "~/processed"

# ...or delete them instead (not both)
# delete_after_upload = true
```

### Method 2: Multiple Terminal Sessions (Alternative)

Run each daemon in separate terminal sessions:

```bash
# Terminal 1: Periodic download sync (checks every 5 minutes)
putio-sync download --all --daemon --interval 300 --skip-existing --progress none

# Terminal 2: Torrent watcher (checks every minute)
putio-sync transfers add --watch ~/Downloads/torrents --daemon --interval 60
```

### Method 3: Configuration File Setup

Configure everything in `~/.putiosync/config.toml` for consistent behavior:

```toml
[auth]
auth_method = "Token"
token = "YOUR_OAUTH_TOKEN"

[download]
workers = 4
target_directory = "~/Downloads/putio"
on_existing = "resume"
delete_after_download = true
progress_style = "none"  # Better for daemon mode
whitelist_patterns = "*.mkv,*.mp4,*.avi,*.mp3,*.flac"
blacklist_patterns = "*.exe,*.bat,*.msi"

[watch]
refresh_cycle = 60
paths = ["~/Downloads/torrents", "~/Watch/putio", "/media/torrents"]
# archive_directory = "~/processed"        # Move processed files here (optional)
# delete_after_upload = true               # Delete files after upload (optional)

# Notifications: email in [notifications.smtp], or a webhook/command in [[hooks]]
```

Then run the daemons with simplified commands:

```bash
# Download daemon (uses config.toml settings)
putio-sync download --all --daemon --interval 300

# Watch daemon (uses config.toml watch.paths)
putio-sync transfers add --daemon --interval 60 --watch ~/Downloads/torrents ~/Watch/putio
```
```
docker run --env PUTIO_SYNC_CONFIG=/config/config.toml --volume "/path/to/config:/config" --volume "/path/to/downloads:/downloads" --volume /path/to/watch:/watches/torrents ghcr.io/devclinton/putio-sync:latest
```
### Method 4: Systemd Services (Linux)

Create systemd service files for automatic startup:

**Download Service** (`~/.config/systemd/user/putio-sync-download.service`):
```ini
[Unit]
Description=Put.io Download Sync Daemon
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
ExecStart=/usr/local/bin/putio-sync download --all --daemon --interval 300 --skip-existing --progress none
Restart=always
RestartSec=30
Environment=RUST_LOG=info

[Install]
WantedBy=default.target
```

**Watch Service** (`~/.config/systemd/user/putio-sync-watch.service`):
```ini
[Unit]
Description=Put.io Torrent Watch Daemon
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
ExecStart=/usr/local/bin/putio-sync transfers add --daemon --interval 60 --watch %h/Downloads/torrents %h/Watch/putio
Restart=always
RestartSec=30
Environment=RUST_LOG=info

[Install]
WantedBy=default.target
```

Enable and start the services:
```bash
systemctl --user daemon-reload
systemctl --user enable putio-sync-download.service
systemctl --user enable putio-sync-watch.service
systemctl --user start putio-sync-download.service
systemctl --user start putio-sync-watch.service

# Check status
systemctl --user status putio-sync-download.service
systemctl --user status putio-sync-watch.service
```

### Method 5: Docker Compose

Create a `docker-compose.yml` for both services:

```yaml
version: '3.8'

services:
  # New unified daemon approach (recommended)
  putio-sync-daemon:
    image: ghcr.io/devclinton/putio-sync:latest
    container_name: putio-sync-daemon
    restart: unless-stopped
    volumes:
      - ~/.putiosync:/config
      - ~/Downloads/putio:/downloads
      - ~/Downloads/torrents:/torrents
      - ~/Watch/putio:/watch
    environment:
      - RUST_LOG=info
    command: >
      putio-sync daemon 
      --download-interval 300 
      --watch-interval 60 
      --watch /torrents /watch
      --skip-existing
    # Delete-after and file filters come from config.toml (download.delete_after_download,
    # download.whitelist_patterns): the daemon ignores --delete-after and --filter.
    healthcheck:
      # `health` exits 0 when healthy and 1 on any warning or problem. It also fails
      # on a config file that does not load, and while the download folder is held
      # (missing, not confirmed with `putio-sync folder confirm`, or not writable):
      # nothing downloads then, and a restart does not fix it.
      test: ["CMD", "putio-sync", "health"]
      interval: 30s
      timeout: 10s
      retries: 3

  # Alternative: Separate services (if you prefer the old approach)
  putio-sync-download:
    image: ghcr.io/devclinton/putio-sync:latest
    container_name: putio-sync-download
    restart: unless-stopped
    profiles: ["separate"]  # Only runs when 'separate' profile is used
    volumes:
      - ~/.putiosync:/config
      - ~/Downloads/putio:/downloads
    environment:
      - RUST_LOG=info
    command: >
      putio-sync download --all --daemon --interval 300 
      --skip-existing --progress none --delete-after

  putio-sync-watch:
    image: ghcr.io/devclinton/putio-sync:latest
    container_name: putio-sync-watch
    restart: unless-stopped
    profiles: ["separate"]  # Only runs when 'separate' profile is used
    volumes:
      - ~/.putiosync:/config
      - ~/Downloads/torrents:/torrents
      - ~/Watch/putio:/watch
    environment:
      - RUST_LOG=info
    command: >
      putio-sync transfers add --daemon --interval 60 
      --watch /torrents /watch
```

Start with Docker Compose:
```bash
# Start unified daemon (recommended)
docker-compose up -d putio-sync-daemon

# Or start separate services (old approach)  
docker-compose --profile separate up -d

# View logs
docker-compose logs -f putio-sync-daemon
# OR for separate services:
# docker-compose logs -f putio-sync-download putio-sync-watch

# Check status
docker-compose ps
```

### Method 6: Process Management with PM2 (Node.js)

Install PM2 and create ecosystem file `ecosystem.config.js`:

```javascript
module.exports = {
  apps: [
    {
      name: 'putio-sync-download',
      script: 'putio-sync',
      args: 'download --all --daemon --interval 300 --skip-existing --progress none',
      instances: 1,
      autorestart: true,
      watch: false,
      max_memory_restart: '1G',
      env: {
        RUST_LOG: 'info'
      }
    },
    {
      name: 'putio-sync-watch',
      script: 'putio-sync',
      args: 'create --daemon --interval 60 --watch ~/Downloads/torrents ~/Watch/putio',
      instances: 1,
      autorestart: true,
      watch: false,
      max_memory_restart: '512M',
      env: {
        RUST_LOG: 'info'
      }
    }
  ]
};
```

```bash
# Install PM2
npm install -g pm2

# Start services
pm2 start ecosystem.config.js

# Monitor
pm2 monit
pm2 logs putio-sync-download
pm2 logs putio-sync-watch

# Auto-startup on boot
pm2 startup
pm2 save
```

### Configuration Tips

1. **Avoid Conflicts**: Use different `--interval` values to prevent both processes from hitting the API simultaneously
2. **Resource Management**: Set appropriate `workers` limits based on your bandwidth
3. **Logging**: Use `RUST_LOG=info` for production, `debug` for troubleshooting
4. **Storage**: Ensure sufficient disk space for downloads
5. **Monitoring**: Use `--progress none` for daemon mode to reduce log noise

### Watch Directory Structure

Organize your watch directories by content type:

```
~/Downloads/
├── torrents/          # Main torrent drop folder
│   ├── movies/        # Movie torrents
│   ├── tv/           # TV show torrents
│   └── music/        # Music torrents
├── putio/            # Downloaded files destination
│   ├── movies/
│   ├── tv/
│   └── music/
└── temp/             # Temporary processing
```

### Database Location

The queue, download history and stats are stored in `.putiosync.db` next to the config
file: `~/.putiosync/.putiosync.db`, or `/config/.putiosync.db` in Docker. Set another
place with:

```toml
[database]
path = "/var/lib/putio-sync/putio.db"   # relative paths are relative to the config folder
```

Keep it on a local disk; SQLite locking is unreliable on NFS and SMB shares. Up to 0.2.x
the database was `<download folder>/.putiosync.db`. The first start of a newer version
moves it next to the config file (with its `-wal` and `-shm` files) and logs one line
saying where. If both exist, the new one is used and the daemon and `putio-sync doctor`
warn about the old one, which you can delete.
