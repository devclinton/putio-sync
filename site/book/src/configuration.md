## Language

The CLI's help, command output, prompts, table headers and doctor report come in the web
UI's 39 languages as well as English. The language is the first of these that names one
putio-sync has:

1. `--lang <code>`, anywhere on the command line: `putio-sync --lang de status`
2. the `PUTIO_SYNC_LANG` environment variable
3. `language` under `[ui]` in the config file (the web UI's "Automatic" uses it too)
4. the system locale: `LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`
5. English

`putio-sync languages` lists the codes and says which one is in use and why. A code
putio-sync does not have prints one line on standard error and the next choice is used;
`-q` hides the line, and the exit code does not change. `C` and `POSIX` mean English.

```toml
[ui]
language = "de"
```

Some things are the same in every language, so scripts keep working: `--json` and `--csv`
output, exit codes, log lines, command, flag and value names, and the text of an error after
the translated `Error:`. A yes/no question takes `y` or `yes` as well as the language's own
word. The translations are machine-made; a string with no translation shows in English.
The catalogs are `putio-sync-cli/i18n/<code>.json`, and a correction is an edit to one
line. A build without the `i18n` feature has English only.

## Color

Console log lines are colored on a terminal and plain everywhere else: in a file, a pipe
or a container's log. `color` under `[logging]` changes that to `"always"` or `"never"`,
and `--color auto|always|never`, anywhere on the command line, decides for one run:
`putio-sync --color never status`. `auto` also leaves color out when `NO_COLOR` is set or
`TERM` is `dumb`. The log file is never colored.

## Configuration

Configuration is stored at `~/.putiosync/config.toml`. See `config.example.toml` for a complete example with all options documented.

### Path Handling

putio-sync supports flexible path formats for all directory configurations:

- **Absolute paths**: `/home/user/Downloads` (exact path)
- **Relative paths**: `./downloads`, `downloads` (relative to current directory)  
- **Home directory**: `~/Downloads` (expands to user home)
- **Current directory**: `.` (current working directory)

Examples:
```toml
[download]
target_directory = "~/Downloads/putio"      # Expands to /home/user/Downloads/putio
# target_directory = "/mnt/downloads"       # Absolute path
# target_directory = "./downloads"          # Relative to current directory

[watch] 
paths = [
    "~/Downloads/torrents",                 # Home relative
    "/var/watch/torrents",                  # Absolute path
    "./torrent-watch"                       # Current directory relative
]
```

### Download Configuration

Configure download behavior including streaming buffer size and resume support:

- **Streaming**: Files are downloaded using efficient buffered streaming
- **Buffer Size**: Configurable buffer for reading/writing (default: 16MB)
- **Resume Support**: Automatic resume using HTTP range requests for interrupted downloads
- **Recommended**: 16-32MB buffer size for optimal performance

```toml
[download]
buffer_size_mb = 16        # Stream buffer size for downloads
resume_enabled = true      # Enable automatic resume
on_existing = "resume"     # A file already on disk: resume, overwrite or keep_both
min_free_space_mb = 5120   # Hold new downloads under this much free space; 0 = off
pause_free_space_mb = 0    # Pause every download under this much free space; 0 = off
resume_free_space_mb = 0   # A pause ends at this much free; 0 = 1024 MB above the pause level
```

**Low disk space.** While the download folder has less than `min_free_space_mb` free
(1 MB is 1 048 576 bytes; default 5120, so 5 GB), no new download starts, and neither
does a file that would take the free space under the minimum. Downloads that are already
running continue. The daemon logs a warning once, the Status page shows a "Low disk
space" notice (`low_disk` in `GET /status`), and downloads start again by themselves when
space is back. Doctor's disk check reports the same floor. Set it to `0` to turn this off.

**Disk pause.** `pause_free_space_mb` is the harder stop: while the download folder has
less free space than this, nothing new starts and running downloads pause where they are.
They go on by themselves once `resume_free_space_mb` is free (0 means 1024 MB above the
pause level; it must be above the pause level), so a disk that hovers at the limit does not
flap. Free space that can't be read does not start a pause. Waiting rows say `Paused for
disk space` with both levels.

**Download hours.** Downloads run only inside the `[[download.windows]]` entries; with
none they run at any time. Outside them the queue waits, running downloads pause, and
each waiting row says when the hours reopen. Entries are written like the bandwidth
schedule's (`days`, `start`, `end`, in the daemon's local time; an end before the start
runs past midnight), there may be up to 50, and overlapping ones simply add up. On the
night clocks change, a window follows the wall clock.

```toml
[[download.windows]]       # weeknights
days = "mon-fri"
start = "23:00"
end = "07:00"

[[download.windows]]       # all weekend
days = "sat,sun"
start = "00:00"
end = "24:00"
```

Both rules are in Settings › Downloads › Download hours and disk pause, apply without a
restart, hold the one-off `download` command too, and pause verify runs that follow
bandwidth pauses. Mistakes are refused with the entry and field named, such as
`download.windows entry 1: start '25:00': expected HH:MM between 00:00 and 23:59`.

### Download folder guard

A download folder on a NAS share or mounted volume can be missing for a while: the share
is not mounted yet when the daemon starts, or it drops. putio-sync then holds the queue
instead of filling the disk underneath the mount point. While it is held nothing new
starts, running downloads pause where they are, and nothing is deleted from Put.io. It
checks the folder about once a second and goes on by itself within a few seconds once it
is back.

```toml
[download]
target_directory = "/downloads"
require_folder_marker = true   # Hold until the folder has its .putio-sync-folder file
```

The folder is held when it:

- **does not exist.** putio-sync never creates the download folder itself; mount the
  share or check the container's volume.
- **has no `.putio-sync-folder` file**, while `require_folder_marker` is on (the
  default). An empty folder where a share should be is the usual sign that the share is
  not mounted. The setup wizard writes the file into the folder you choose, and an
  existing install writes it when the folder still holds files putio-sync downloaded.
  If Sonarr or Radarr move every file away, confirm the folder once with **Use this
  folder** on the Status page or `putio-sync folder confirm`.
- **can't be written to**, or **does not answer within 3 seconds** (a share that hangs).

The Status page headline, the Queue and Active pages, `putio-sync status`,
`putio-sync health` (which exits 1 while the folder is held) and Doctor say which it is
and what to do; **Check now** on Status or Doctor looks again at once.
Changing the download folder in Settings asks first and writes the file into the new
folder.

**Moving the download folder.** Mount or create the new folder first, then change it in
Settings › Downloads, which asks and marks it. When editing the config file instead, run
`putio-sync folder confirm /new/path` before the change, or downloads hold for the
missing marker until you do. Turning `require_folder_marker` off ends a marker hold
without a restart. The
one-off `download --download-dir` command does not require the file.

Watch folders (`.torrent` and `.magnet` files) are not checked by the guard.

### When a file already exists

If a file is already at its local path and the download history does not list it as
done, `[download] on_existing` decides what happens:

| Choice | What is on disk | Result |
|---|---|---|
| `resume` (default) | Same size and CRC32 as on Put.io | Skipped, and recorded as downloaded |
| | Smaller | Continued from where it stops, then checked against Put.io's CRC32; a mismatch downloads it again from the start |
| | Larger, or same size with another CRC32 | Kept; the new file is saved as `name (1).ext` |
| `overwrite` | Anything | Downloaded again; the old file is replaced only once the new copy is complete |
| `keep_both` | A complete copy | Skipped |
| | Anything else | Kept; the new file is saved as `name (1).ext`, `name (2).ext`, … |

- Complete means the same size as on Put.io, and the same CRC32 when Put.io has one. The
  check reads the local file once; the Queue page shows "Checking" meanwhile.
- A folder at the file's path is never touched: the download fails with an error.
- A numbered name is kept on the queue row, so a restart resumes the same file.
- Radarr/Sonarr download-client items never get a numbered name, since those apps expect
  the file at its own path: they overwrite instead.
- `resume_enabled = false` (or `--no-resume`) starts partial files over instead of
  continuing them.
- `skip_existing` is replaced and still read: `true` is `resume`, `false` is `overwrite`. A
  save from the web UI writes `on_existing` and removes it.
- `--on-existing` sets it for one `download` or `daemon` run; folder rules can set it per
  folder.
- History shows the path a file was saved to when it differs, and a badge for resumed,
  restarted, overwritten and saved-as files; `putio_sync_existing_files_total` counts each
  outcome.

### Tidy folders for downloads

By default a download lands where it sat on Put.io, under its release name. With
`[download.layout]` it lands in the folders a media server expects:

```toml
[download.layout]
tv = true                   # TV Shows/Some Show/Season 01/Some Show - S01E02.mkv
tv_folder = "TV Shows"
movies = true               # Movies/A Film (2019)/A Film (2019).mkv
movies_folder = "Movies"
```

The same switches are in the web UI under Settings, Downloads, Tidy folders, and in the
`layout` object of `GET` and `PUT /settings/download`; a `PUT` without `layout` leaves it
as it is, and one with only some of the four values sets the others to their defaults. A change applies from the next download.

- Both folders are inside the download folder; a path with a leading `/` or `..` is refused.
- The show, season, episode, film and year are read from the release name, as the Organise
  panel does for files on Put.io. A file no kind reads stays where Put.io had it.
- Files that Radarr or Sonarr asked for keep their path, so their import still finds them.
- A plugin's `folder` and `rename` answers each win over the layout: a plugin that only
  names the folder still gets the layout's file name.
- When the tidy path is taken by another file (the same episode in another quality, or a
  copy you already had), that file is left alone and the new one is saved beside it as
  `Name (1).mkv`, whatever "when a file already exists" is set to.
- Watch-folder downloads that the processing pipeline stages keep their release folder.
- Files already downloaded are not moved. Changing the setting while a file is partly
  downloaded starts that file again at its new place.

### Bandwidth schedules

`bandwidth_limit_bytes_per_sec` caps all downloads together, not each worker. A schedule
changes the cap by time of day and day of week; the first entry that contains the
current time wins, and outside every entry the default limit applies:

```toml
[download]
bandwidth_limit_bytes_per_sec = 5242880   # 5 MiB/s; leave out for unlimited
slow_limit_bytes_per_sec = 1048576        # used by "Slow 1 h" (default 1 MiB/s)

[[download.bandwidth_schedule]]
days = "daily"
start = "01:00"
end = "07:00"
limit = "unlimited"

[[download.bandwidth_schedule]]
days = "mon-fri"
start = "18:00"
end = "23:00"
limit = "paused"

[[download.bandwidth_schedule]]
days = "fri,sat"
start = "22:00"
end = "02:00"     # past midnight: Friday 22:00 to Saturday 02:00, and Saturday to Sunday
limit = 2097152   # 2 MiB/s
```

- `days`: `daily`, `weekdays`, `weekends`, a day (`mon` or `monday`), a range
  (`mon-fri`, `fri-mon`) or a comma list (`sat,sun`), in any case.
- `start` is `00:00` to `23:59` and `end` is `00:01` to `24:00`; an end before the start
  runs past midnight and belongs to the start day. `00:00` to `24:00` is a whole day.
- `limit` is `"unlimited"`, `"paused"` or bytes per second (above 0). At most 50 entries.

Times are the daemon's **local time**. In Docker set `TZ` (for example
`TZ=Europe/London`), otherwise it is UTC; the Status page and the doctor show the
daemon's time and UTC offset so you can check. Daylight-saving changes follow the
clock: a 01:00–07:00 entry is six hours most nights and five or seven on the change night.

A new limit, from the schedule or a save in Settings, applies to running downloads
within about a second. While paused, running downloads wait and nothing new starts.

The **Bandwidth** card on the Status page shows the limit in force, why (the default,
schedule entry N, or a pause), when it next changes, and the daemon's time. **Pause 1 h**
stops downloads and **Slow 1 h** drops to `slow_limit_bytes_per_sec` (or the schedule's
limit, if lower) for an hour; **Resume schedule** ends either early. These survive a
restart until they end. The API is `PUT /bandwidth/override` (`{"mode": "pause" | "slow",
"minutes": 60}`) and `DELETE /bandwidth/override`.

Mistakes are refused with the entry and field named, for example `download.bandwidth_schedule
entry 1: start '25:00': expected HH:MM between 00:00 and 23:59`. Overlapping entries, a
schedule that pauses the whole week, and limits under 64 KiB/s are allowed but warned
about in Settings and by the doctor. The one-off `download --bandwidth-limit` holds that
limit for the whole run and ignores the schedule.

### Download verification

Each download is checked against Put.io before it gets its real name. The CRC32 is
worked out while the file streams, so a new file is not read twice; a resumed file reads
back only the part already on disk. Where Put.io has no CRC32, the size is the check.

A file that does not match is downloaded again, up to `verify_max_redownloads` times;
then the download fails with reason `integrity`, the bad copy is deleted and nothing is
removed from Put.io, even with `delete_after_download`. `verify.passed` comes before
`download.finished`, so a media-server refresh only sees checked files.

```toml
[download]
verify = true                        # check each new download
verify_max_redownloads = 2           # 0 to 5; then the download fails
verify_read_limit_mb_per_sec = 50    # how fast a verify run reads from disk, 1 to 10000
verify_follow_bandwidth_pause = true # a run waits while the bandwidth schedule pauses
```

**Verify everything**, on the History page, checks files already downloaded: it reads
each one from disk at the read limit, compares it with Put.io, and queues a mismatch to be
downloaded over (or only reports it, with **Report only**). A file changed on disk after
it was downloaded, by a post-processing script for example, is only reported, never
downloaded over. It can be paused, resumed and
stopped, waits while downloads are paused by the bandwidth schedule or **Pause 1 h**, and
skips a file being downloaded. Results are verified, mismatch, missing (gone from disk),
not on Put.io, busy, unreadable and not checked. On the Local files page, **Verify** checks
the ticked files, or everything under ticked folders.

History shows how each download was checked (CRC32, size or not checked) and how many
times it was downloaded again. The Queue and Active pages show **Verifying** while a
resumed file is read back. The doctor's **Download verification** check warns when
verification is off, a download failed its check in the last 7 days, or the last run
found mismatches that are still open.

### Basic Configuration

```toml
[auth]
auth_method = "Token"
token = "YOUR_OAUTH_TOKEN"

[download]
workers = 2
target_directory = "~/Downloads/putio"  # Supports ~, absolute, and relative paths
buffer_size_mb = 16                     # Stream buffer size for downloads
resume_enabled = true                   # Enable automatic resume
on_existing = "resume"                  # Skip complete files, continue partial ones
delete_after_download = true            # Clean up Put.io after successful downloads
progress_style = "per-file"             # Progress bar style
sort_order = "by-date"                  # File sorting order
max_retries = 3                         # Retry failed downloads
bandwidth_limit_bytes_per_sec = 1048576 # Optional: 1 MB/s limit

[watch]
refresh_cycle = 60
paths = []
```

### Cloud provider

```toml
[provider]
name = "putio"
```

`name` says which cloud provider this install signs in to from `[auth]`. A second one
can be added beside it with a `[providers.<name>]` section (experimental): see
[Use Put.io and Real-Debrid together](guides/two-providers.md).
`putio` is the default, so a config file without this section works as before. The other
name is `real-debrid`, which is experimental and has not been tested against a real
account: see [Real-Debrid](real-debrid.md). Any other name is a config error:
`putio-sync server` and `putio-sync daemon` say which names this version supports and do
not start.

The key is read once at startup: change it in the config file, or with **Make default**
under **Settings › Providers**, and restart.

Not every provider can do everything Put.io does (folders, uploading a `.torrent` file,
retrying a transfer and so on). What the provider in use cannot do is switched off: the
web UI greys the control out with the reason, the API answers `501` with a message, a
command says it is not available, and the doctor marks the check as skipped.
`GET /status` lists the provider and what it can do under `provider`.

### Environment Variables

- `PUTIO_SYNC_CONFIG`: Custom config file path
- `RUST_LOG`: Log level (error, warn, info, debug, trace). When set, it replaces
  `[logging] level` from the config file. The startup line `Log level level=... source=Env`
  (or `source=Config`) shows which one is in effect.
- `PUTIO_SYNC_API_TOKEN`, `PUTIO_SYNC_API_LISTEN`, `PUTIO_SYNC_API_BIND`: web UI and API
  listener, see [Web UI](web-ui.md#web-ui).
- `PUTIO_SYNC_INSTALL`: how this copy was installed, when the update notice names the wrong
  update command. One of `snap`, `flatpak`, `unraid`, `casaos`, `umbrel`, `container`,
  `homebrew`, `deb`, `winget`, `pkg`, `setup`, `archive`, `unknown`. `GET /status` shows the
  detected one as `install_channel`. The images set `PUTIO_SYNC_IMAGE` and
  `PUTIO_SYNC_IMAGE_VARIANT` so the notice can name the right `docker pull`.
