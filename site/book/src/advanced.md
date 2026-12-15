## Advanced Features

### Folder Rules

A rule applies to a Put.io folder and everything below it. Its path is relative to
the Put.io root, which is also where the files land under `target_directory`. Each
setting is optional: for each one, the deepest rule that sets it wins, and anything
no rule sets comes from `[download]`.

| Setting | Effect |
|---|---|
| `preset` | Which types download: `video`, `audio`, `ebooks`, `no-binaries`, `everything`, or a preset of your own |
| `allow`, `block` | Extra extensions on top of the preset |
| `include` | Only download files matching this pattern ("Only download"); `""` clears an inherited one |
| `exclude` | Never download files matching this pattern ("Never download"); `""` clears an inherited one |
| `skip` | Download nothing in this folder |
| `mode` | `download` or `stream`: stream keeps the files on Put.io for the [media server](media-server.md#media-server) |
| `delete_blocked` | Delete the files this rule blocks from Put.io, with one call per sync (with `include`, every file that doesn't match it) |
| `delete_after_download`, `on_existing` | Override the `[download]` values for this folder (an old rule's `skip_existing` is still read) |

The type filter starts at the root with `blocked_extensions`. A rule's preset
replaces the filter it inherits; its `allow` and `block` extensions apply after that.
A blocked extension wins over an allow list. The patterns are checked first: a file
matching `exclude`, or not matching `include`, is blocked whatever its type. Patterns
only ever block; they never let through a type the filter blocks. At the root they come
from `whitelist_patterns` and `blacklist_patterns` (see [Filtering](#filtering)).

```toml
[[download.rules]]
path = "Shows"
preset = "video"
allow = ["srt"]
exclude = "*sample* OR Sample/*"

[[download.rules]]
path = "Books"
preset = "ebooks"
delete_blocked = true

[download.presets.comics]   # a new preset, or a built-in name to change its list
only = ["cbz", "cbr"]
```

On the web UI's Put.io page, each folder has a card showing its effective rule and
where each part comes from. **Set rule** opens an editor with a **Preview** button
that lists what each file below the folder would get, and a sample of the files that
download; when a save would delete files
from Put.io, it asks first. File rows show a `blocked` or `skipped` badge. Settings
lists every rule, lets you edit presets, and shows the recently blocked files with
the rule that decided each one (also logged). Saves keep the rest of `config.toml` as
it is. Under `daemon` they apply from the next sync; under `server` they reach only the
API's own downloads.

### Put.io Storage

The Put.io page opens with a **Storage** card: used, free and total with a bar, and the
ten biggest top-level files and folders with their share. When less than
`warn_free_percent` is free, the card, the Status page and the doctor warn (below 2% the
doctor reports a problem). Prometheus gets `putio_sync_putio_storage_size_bytes` and
`putio_sync_putio_storage_used_bytes`, refreshed every 15 minutes under `daemon`.

**Free up space** lists the files it would delete, oldest added first, until
`target_free_percent` is free, with the total and what free space would come to. Nothing
is deleted until you confirm, and only the files in that preview are deleted. A file is
only ever a candidate when all of these hold:

- it has a completed download here of the same size, and the local copy still exists at
  that size
- that local copy is known to be this file: putio-sync downloaded it, or a file that was
  already there matched its checksum. A same-size file that was already there with
  nothing to compare it to may be another file, so it never counts
- it is not queued, downloading or paused
- it, and no folder above it, is shared
- it is not part of an unfinished transfer (its file, or the folder it saves to)

Each file is checked again just before it is deleted; one that changed is skipped with
the reason. Folders are never deleted. A preview lists at most 1,000 files and is valid
for 30 minutes. Every run that deleted something is listed under **Recent runs** with its
files, and each file shows in History as deleted.

```toml
[storage]
warn_free_percent = 10     # warn below this percent free (1-89)
target_free_percent = 20   # free up until this percent is free (above warn, up to 90)
auto_free = false          # daemon: free up once a day when below the warning level
run_at = "02:30"           # time of day for the automatic run, 24-hour local time
budget_enabled = false     # daemon: delete old downloaded files to stay under the budget
budget_used_percent = 90   # the budget: the share of the account that may be used (10-99)
```

**Storage budget.** With `budget_enabled = true` the daemon keeps the account under
`budget_used_percent`: about every 15 minutes it reads the account, and when more than
the budget is used it deletes the oldest files until it is back under. It deletes, so it
is off by default, and it only ever deletes a file that passes every rule above: a
finished, checked download is recorded for it and the local file is there with the
same size. Each file is checked again right before its delete, each deletion is logged (`Deleted
Put.io file to free space`, `trigger=budget`), shows in History, and is listed under
**Recent runs** as a `storage budget` run; hooks get `cleanup.deleted` with
`reason: "storage_budget"`. When it is over budget and nothing may be deleted it says so
in the log and looks again in an hour. Settings › Put.io › Put.io storage has **Preview
what it would delete**, which lists the files for the budget you entered and deletes
nothing; the switch there can be turned on only after that preview. (The config file and
the API can turn it on without one.) `POST /putio/storage/budget/preview`
(`{"used_percent": 80}`, or no body for the saved budget) is the same dry run.

The same settings are in the web UI under Settings › Put.io › Put.io storage, and the CLI has
[`files free-space`](commands.md#files-free-space). The API is `GET /putio/storage`,
`POST /putio/storage/plan`, `POST /putio/storage/free` (`{plan_id, file_ids}`) and
`GET /putio/storage/runs`.

**Forecast.** The Stats page says when the download disk and the Put.io account fill.
The daemon stores one reading an hour of each (30 days are kept) and fits a line through
the last week. It gives a date only with at least a day of readings; otherwise it says
that there is not enough data, or that the disk is not filling up (level or falling use,
or more than ten years away). `GET /stats/forecast` returns `local` and `putio`, each
with `state` (`filling`, `not_enough_data`, `not_growing`, `full`), `total_bytes`,
`used_bytes`, `rate_bytes_per_day`, `days_left` and `full_at`.

### Put.io Empty-Folder Cleanup

Removes empty folders from your Put.io account. A folder counts as empty when it holds
nothing, or only folders that are themselves empty, so a whole empty tree goes in one run
(deepest first). Set `nested = false` to remove only folders with nothing at all in
them; their parents then go on later runs. It never removes:

- the root;
- `watch.parent_folder_id` and `sync.remote_parent_id`;
- shared folders (they also keep their parent);
- folders that unfinished transfers save to;
- folders younger than `min_age_hours` (default 24), so a folder a new transfer just
  created survives.

A folder that is kept for any reason keeps its parents too. Run it by hand with
`putio-sync files clean-empty` (`--dry-run` to preview), `POST /putio/cleanup/empty-folders`,
or **Remove empty folders** on the web UI's Put.io page, which previews the list and asks
before deleting. Turn on the daily run in `[cleanup]` or in Settings › Put.io › Put.io cleanup:

```toml
[cleanup]
enabled = true      # daily run; daemon only, off by default
run_at = "03:00"    # local time, 24-hour HH:MM
min_age_hours = 24
nested = true       # also remove folders whose sub-folders are all empty
```

The daily run deletes (it has no dry run) and is not caught up if the daemon was down at
`run_at`. "Local" is the process's time zone: in Docker set `TZ` (e.g.
`TZ=Europe/London`), otherwise it is UTC. Only one run happens at a time; each removed
folder is logged with its id, path and age.

### Doctor

The doctor runs read-only health checks and reports each one as OK, warning, problem or
skipped, in plain English with a suggestion. Run it with `putio-sync doctor`, on the web
UI's **Doctor** page (`#/doctor`, with **Run now**), or with `POST /doctor/run`. The
daemon also runs it 2 minutes after it starts and then every `interval_minutes`.

| Area | Check | Warning / problem when |
|---|---|---|
| Put.io | Put.io sign-in | The token is rejected (problem) |
| | Put.io storage | 90% used (warning), 98% (problem) |
| | Transfers | A transfer is stalled (warning; needs the daemon) or failed (problem) |
| | Empty folders | The empty-folder cleanup would remove something |
| | Duplicate files | Files of 1 MB or more with the same name and size |
| | Leftover .torrent files | A .torrent file in the account matches no transfer |
| | Watch folder | A watched file waited over an hour without becoming a transfer |
| Sync | Queue entries for deleted files | A queue row points at a file Put.io no longer has |
| | Failing downloads | A download failed 3 or more times |
| | Leftover partial downloads | A `.downloading` file older than an hour that no download owns |
| | Bandwidth limit | Shows the download limit in force, its source and the daemon's time; a pause from the Status page is a warning until it ends |
| | Download verification | Verification is off, a download failed its check in the last 7 days, or the last verify run found mismatches still open (warning) |
| | Library check | A file on Put.io was never downloaded, a download is incomplete or fails its check, or a downloaded file that should have been deleted is still on Put.io (warning). See the [Library check page](web-ui.md#library-check) |
| This machine | Download folder | The folder is missing or not writable, or it has no `.putio-sync-folder` file so downloads are held (problem). Fix the hold with **Use this folder** or `putio-sync folder confirm`; see [Download folder guard](configuration.md#download-folder-guard) |
| | Disk space | Under 10% free, or less than the queue needs (warning); under 2% (problem) |
| | Database | SQLite's integrity check fails (problem) |
| | Config file | Unknown keys, or settings that are probably a mistake |
| | Crashes | putio-sync panicked or stopped without a report in the last 7 days and the report is not dismissed (warning) |
| | Event hooks | An enabled command hook's program is missing or not executable (problem); a hook's last run failed in the last 24 hours (warning; needs the daemon) |
| | Plugins | An enabled plugin can't load (problem); a plugin needs host approval or a required setting, settings name a plugin that isn't found, a pipeline step names a plugin that is missing, off, broken or has no `on_item`, or an enabled plugin's last run failed in the last 24 hours (warning) |
| Connection | Put.io reachability | Put.io can't be reached (problem), errors or is slow (warning) |
| | Rate limit | Under 10% of requests left, or Put.io is limiting now |
| | Clock | This machine's clock is over 60 s off Put.io's (warning), 300 s (problem) |
| | Tailscale | Tailscale sign-in or a tailnet address (`tailnet:<port>` or tailnet-only) is on and Tailscale isn't running, has no tailnet address, or no user is allowed (warning) |
| | Listening addresses | An API or metrics entry has no address now, e.g. an interface that is missing or down; or Tailscale sign-in is on while the API listens on loopback (warning) |
| | Release search | A search server is set under `[search]` and it can't be reached, refuses the API key or does not answer as a Torznab feed (problem); its feed offers no plain search (warning). Skipped when none is set |

Fixes, on the check's line in the UI or with `putio-sync doctor --fix <id>`:

| Fix | Does | Asks first |
|---|---|---|
| `transfers.retry` | Retries failed transfers | No |
| `transfers.readd` | Cancels stalled transfers and adds their magnet again | Yes |
| `empty_folders.clean` | Runs the empty-folder cleanup, after a dry run shows the same folders | Yes |
| `dead_queue_rows.remove` | Removes queue rows for files deleted from Put.io | Yes |
| `failing_downloads.requeue` | Puts failing downloads back in the queue | No |
| `orphan_partials.delete` | Deletes leftover partial files inside the download folder | Yes |

Every fix checks again first and acts only on the listed items that still qualify; the
rest are reported as skipped. The report never includes the token or magnet links.

```toml
[doctor]
enabled = true          # scheduled runs in the daemon; manual runs always work
interval_minutes = 60   # values below 5 count as 5
```

The daemon publishes each check's result as `putio_sync_doctor_check_status`. An example
alert:

```yaml
- alert: PutioSyncDoctorProblem
  expr: putio_sync_doctor_check_status == 2
  for: 2h
  annotations:
    summary: "putio-sync doctor: {{ $labels.check }} has a problem"
```

### Streaming Downloads

All downloads use efficient buffered streaming with automatic resume support:

```bash
# Download with custom buffer size
putio-sync download --all --buffer-size 32MB --workers 4

# Resume is enabled by default - interrupted downloads automatically continue
putio-sync download --all
```

### Filtering

`[download] whitelist_patterns` (**Only download** in Settings) and `blacklist_patterns`
(**Never download**) apply wherever folder rules do. Before
this release they were saved but not applied; a value you set earlier now takes effect.
Folder rules can override them with `include` and `exclude`.

```toml
[download]
whitelist_patterns = "*.mkv,*.mp4"          # or "*.{mkv,mp4}", or "*.mkv OR *.mp4"
blacklist_patterns = "*sample* OR *.exe"
```

The patterns use the same language as the filter boxes of the web UI:

| Pattern | Matches |
|---|---|
| `*.mkv` | names ending in `.mkv`; `*` is any run of characters, `?` one character |
| `sample` | names containing `sample` (a term without `*` or `?` matches anywhere) |
| `*.mkv OR *.mp4`, `*.mkv \| *.mp4`, `*.mkv,*.mp4` | either |
| `*.{mkv,mp4}` | either; commas inside braces don't split |
| `*.mkv *1080p*`, `*.mkv AND *1080p*` | both |
| `*.mkv -*sample*`, `*.mkv NOT *sample*` | the first but not the second |
| `Sample/*` | a term with `/` is matched against the path from the Put.io root, e.g. `Movies/Film/Sample/a.mkv` |
| `"My Show*"` | quotes keep spaces |

OR binds tighter than AND, so `*.mkv OR *.mp4 -sample` means (mkv or mp4) and not
sample. Case never matters. Brackets are literal: `*[Ss]ample*` matches `[Ss]ample`,
not `Sample` (use `*sample*`). A pattern with an unclosed quote or brace is refused
when saved and when the config loads; a stray `OR` or brackets give a warning in
Settings and in the doctor's Config check. A blocked file is logged with the pattern
that blocked it, recorded under Recently blocked and counted in the `blocked` metric.
**Preview patterns** in Settings › Rules and filters › File filters shows what the typed patterns would do
across the whole account.

The CLI's `--filter` option (`list`, `download`, `delete`, `queue add`) takes the same
language, matched against the file name. Text that can't mean what was typed, such as an
unclosed quote, stops the command.

#### Executable guard

Fake releases are often executables. Files whose final extension is in
`[download] blocked_extensions` are never queued or downloaded. They stay on Put.io, and
each one is logged once as `WARN Blocked file not downloaded file_id=... extension=exe`.
The sync summary counts them as `Blocked: N`.

```toml
[download]
# Omit to use the default list; set [] to disable the guard.
blocked_extensions = ["exe", "msi", "bat", "cmd", "com", "scr", "pif", "vbs",
                      "js", "jar", "ps1", "lnk", "apk", "dmg", "pkg"]
```

Matching is case-insensitive and uses only the last extension (`a.mkv.exe` is blocked,
`a.exe.mkv` is not). The setting can also be changed through `PUT /settings/download`.

### Progress Styles

Choose from multiple progress bar styles:

- `per-file`: Show progress for each file + overall (default)
- `overall`: Only show overall progress
- `individual`: Only show individual file progress
- `rotating`: Rotate between files and overall
- `none`: No progress bars (useful for logging)

```bash
putio-sync download --all --progress overall
```

### Daemon Mode

Run downloads continuously in the background:

```bash
# Check for new files every 5 minutes
putio-sync download --all --daemon --interval 300 --filter "*.mkv"
```
