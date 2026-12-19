## Commands

### `login`

Authenticate with Put.io using OAuth.

```bash
putio-sync login
```

Opens your browser for authentication and saves the token to your config file.

`putio-sync login --provider real-debrid` signs in to Real-Debrid instead, with a pasted
API token, or with `--device` a code you type at real-debrid.com. A provider that is not
the install's default one is added beside it (`--provider putio` works the same way when
Real-Debrid is the default): see
[Real-Debrid](real-debrid.md#beside-putio).

### Choosing the provider

`files list`, `download`, `files delete`, `transfers` (`list`, `add`, `cancel`,
`retry`), `queue add` and `files free-space` work with Put.io and with Real-Debrid, and take
`--provider putio` or `--provider real-debrid` to use one of them when both are in use.

- With no `--provider`, a list shows what every provider in use holds; `transfers list`
  adds a Provider column (a `provider` field in JSON) when there are several. An id you
  pass is sent to
  the provider that holds it: Real-Debrid ids start with `rd:`, such as `rd:ABC123`.
- `transfers add` sends a new transfer to the default provider unless `--provider` names
  another.
- A command or option a provider cannot do stops before anything is sent: `files
  clean-empty`, a folder path for `files list`, and `--parent-id` are Put.io's only for now.
- `transfers retry rd:…` deletes the failed torrent on Real-Debrid and adds it again, and
  prints its new id.
- `files free-space` on Real-Debrid says it has no storage quota and shows the torrents
  running and the premium days left instead, because there is nothing to free.
- `queue add --all` on Real-Debrid's top level skips the torrents, which list as folders.
  Pass their ids instead.

### `files list`

List files and folders on Put.io. (The old top-level `list`, `delete` and `create` still
work but are hidden and deprecated: use `files list`, `files delete` and `transfers add`.)

```bash
putio-sync files list [OPTIONS] [PATH]

Arguments:
  [PATH]                    Remote folder path or ID [default: root]

Options:
  --provider <NAME>         Use one provider: putio or real-debrid (see Choosing the provider)
  -i, --id <ID>             List a folder by ID instead of path
  -r, --recursive           List files recursively
  -l, --long                Long format (size, date, etc.)
  -f, --filter <PATTERN>    Filter by name pattern, as in folder rules
  -t, --type <TYPE>         file, folder, video, audio, image, archive
      --min-size <SIZE>     Minimum size (e.g., 100MB)
      --max-size <SIZE>     Maximum size
      --sort <FIELD>        name, size, date
      --reverse             Reverse sort order
  -o, --output <FORMAT>     table, json, csv, tree [default: table]
      --output-file <FILE>  Write the output to a file
```

### `download`

Download files from Put.io with support for workers, filtering, and resuming.

```bash
putio-sync download [OPTIONS] [FILES]...

Arguments:
  [FILES]...                Specific file IDs to download

Options:
  --provider <NAME>         Use one provider: putio or real-debrid (see Choosing the provider)
  -a, --all                 Download all files
  -f, --filter <PATTERN>    Filter by name pattern, as in folder rules (e.g., "*.mkv,*.mp4")
  -d, --dir <PATH>          Download directory [default: from config]
  -w, --workers <N>         Number of concurrent workers [default: from config]
  --buffer-size <SIZE>      Buffer size for streaming (e.g., 16MB) [default: from config]
  --no-resume               Start partial downloads over instead of resuming them
  --on-existing <CHOICE>    A file already on disk: resume, overwrite, keep-both [default: from config]
  --skip-existing           Same as --on-existing resume
  --delete-after            Delete from Put.io after download
  --sort <ORDER>            Sort order: by-date, by-name, by-extension, by-size
  --reverse                 Reverse sort order
  --progress <STYLE>        Progress style: per-file, overall, individual, rotating, none
  --daemon                  Run in daemon mode (periodic sync)
  --interval <SECONDS>      Daemon check interval [default: 300]
```

Examples:

```bash
# Download all files with 4 workers
putio-sync download --all --workers 4

# Download only video files
putio-sync download --all --filter "*.mkv,*.mp4"

# Download and delete from Put.io
putio-sync download --all --delete-after

# Download with custom buffer size for streaming
putio-sync download --all --buffer-size 32MB

# Run in daemon mode, checking every 5 minutes
putio-sync download --all --daemon --interval 300
```

### `files delete`

Delete files from Put.io.

```bash
putio-sync files delete [OPTIONS] [FILES]...

Arguments:
  [FILES]...                Specific file IDs to delete

Options:
  --provider <NAME>         Use one provider: putio or real-debrid (see Choosing the provider)
  -a, --all                 Delete all files
  -f, --filter <PATTERN>    Filter files with glob pattern
  -r, --recursive           Delete folders recursively
  --before <DATE>           Delete files before date (e.g., "2026-01")
  --dry-run                 Show what would be deleted without deleting
  -y, --yes                 Skip confirmation prompt
```

Examples:

```bash
# Delete specific files
putio-sync files delete 123456 789012

# Delete files matching pattern (with confirmation)
putio-sync files delete --filter "*.txt"

# Delete all files before a date
putio-sync files delete --all --before "2024-01-01" --yes

# Dry run to see what would be deleted
putio-sync files delete --all --filter "*.log" --dry-run
```

### `files clean-empty`

Remove empty folders from your Put.io account. See
[Put.io Empty-Folder Cleanup](advanced.md#putio-empty-folder-cleanup) for what counts as empty and
what is never removed.

```bash
putio-sync files clean-empty [OPTIONS]

Options:
  --dry-run                 List the folders that would be removed; delete nothing
  -y, --yes                 Skip the confirmation prompt
```

It prints each folder (id, path, age) and a summary line, and asks before deleting unless
`--yes`. It talks to Put.io directly, so the daemon need not be running. The exit code is
non-zero when the run fails or any delete fails.

### `files free-space`

Free Put.io space by deleting the oldest files already downloaded, until
`[storage] target_free_percent` is free. See [Put.io Storage](advanced.md#putio-storage) for which
files are safe to delete.

```bash
putio-sync files free-space [OPTIONS]

Options:
  --provider <NAME>         Use one provider: putio or real-debrid (see Choosing the provider)
  --dry-run                 List the files that would be deleted; delete nothing
  -y, --yes                 Skip the confirmation prompt
```

It prints each file (size, id, date added, Put.io path and local copy) and the totals,
then asks before deleting unless `--yes`. It needs the download database (see
[Database Location](sync-and-watch.md#database-location)). The exit code is non-zero when any delete fails.

### `daemon`

Run putio-sync: sync downloads, watch folders and serve the web UI. This is what the Docker
image runs. With nothing configured it waits in setup mode (see [Using putio-sync](using.md)).

```bash
putio-sync daemon
putio-sync daemon --download-interval 600 --watch ~/torrents
```

Options include `--download-interval` and `--watch-interval` (seconds; they pin the
config values), `-w, --watch` (folders to watch), `-f, --filter`, `--on-existing`,
`--watch-only`, `--download-only`, `--archive-dir` and `--delete-torrents`. Run
`putio-sync daemon --help` for all of them.

### `server`

Start only the HTTP API, with `-d, --download` and `-w, --watch` to switch on the download
and watch jobs. Most people want `daemon`.

```bash
putio-sync server --download --port 15432
```

`-p, --port` sets the port for every API address, and `-b, --bind` listens on one address
only (an IP, an interface name or `tailnet`).

### `setup`

Set up putio-sync in the terminal: Put.io, the download folder and what to download. It
asks what the web wizard asks, runs a dry run and writes the config once. See
[Using putio-sync](using.md#first-run).

```bash
putio-sync setup --download-dir /srv/putio --preset video --yes
```

### `status`

Show system status and health. `-d, --detailed` adds diagnostics and `-j, --json` prints JSON.

```bash
putio-sync status --detailed
```

### `health`

A quick health check for scripts and container health checks. The exit code is 0 when healthy
and 1 when there are issues.

```bash
putio-sync health && echo healthy
```

### `debug`

Print debug information for troubleshooting. Look through it before you paste it into a bug
report, and remove anything private.

```bash
putio-sync debug
```

### `queue`

Manage the download queue: `list` (with `--status` and `-o json`), `add`, `pause`,
`resume`, `remove`, `clear` (finished items), `priority` and `stats`.

```bash
putio-sync queue list --status pending
putio-sync queue add --all --filter "*.mkv" --priority 5
```

### `create`

Deprecated and hidden. Use [`transfers add`](#transfers-add).

### `archive`

Keep a long-term copy of metrics, the database and usage summaries in one archive folder
(`--dir`, default `<config dir>/archive`). Meant to run from cron or a timer.

```bash
putio-sync archive db --keep-days 30
putio-sync archive metrics --prometheus http://192.168.1.60:9090
putio-sync archive summary --prometheus http://192.168.1.60:9090
```

- `archive metrics` saves each finished day of 5-minute resource metrics from Prometheus.
- `archive db` saves a gzipped copy of the database, once a day.
- `archive summary` writes daily and monthly usage CSVs.

`--require-manifest` stops when the archive folder has no `manifest.jsonl`, which guards
against an unmounted share. Exit codes: 0 done, 1 bad arguments or config, 2 Prometheus
error, 3 database error, 4 archive folder error.

### `completions`

Print a shell completion script for bash, zsh, fish, elvish or powershell.

```bash
putio-sync completions bash > /etc/bash_completion.d/putio-sync
```

### `languages`

List the languages the CLI can show, and the one in use. See [Language](configuration.md#language).

```bash
putio-sync languages [--json]
```

### `doctor`

Run the health checks and print a report. See [Doctor](advanced.md#doctor) for what is checked.

```bash
putio-sync doctor [OPTIONS]

Options:
  --json                    Print the report (or the fix result) as JSON on stdout
  --library                 List what Put.io, the download folder and Radarr/Sonarr
                            disagree on, instead of the report
  --fix <ID>                Preview and apply one fix, e.g. dead_queue_rows.remove
  --dry-run                 With --fix: show what it would act on; change nothing
  -y, --yes                 With --fix: skip the confirmation prompt
```

It needs no running daemon and never creates a database. Logs go to stderr, so `--json`
output is clean. Exit codes: 0 ok, 1 warning, 2 problem, 3 the doctor could not run. A
fix that deletes asks first, and with `--json` it needs `--yes` or `--dry-run`.

`--library` lists your Put.io files once and prints the
[Library check](web-ui.md#library-check): each file with its size, the reason and the
fix the web page offers. It changes nothing; the fixes are applied on the page. Exit
codes: 0 nothing to fix, 1 something to fix, 3 the comparison could not be made.

### `folder confirm`

Mark a folder as the real download folder, so downloads held by the
[download folder guard](configuration.md#download-folder-guard) for a missing
`.putio-sync-folder` file go on within a few seconds.

```bash
putio-sync folder confirm [PATH]
```

With no `PATH` it marks the configured `download.target_directory`. It writes the file and
nothing else: a folder that does not exist is an error, never created, because it usually
means the share is not mounted. Run it only when the share is mounted.

### `plugins check`

Check a plugin folder the way **Reload plugins** does. See
[Checking a plugin](../../../PLUGINS.md#checking-a-plugin).

```bash
putio-sync plugins check FOLDER [--json]
```

It needs no config or token. Exit codes: 0 no problems, 1 problems, 2 not a folder.

### `usage-stats`

Show or switch the opt-in usage stats. `show` prints the status and the exact JSON that would be
sent; `enable` and `disable` change `[usage_stats] enabled`. The "What leaves your machine"
section lists every field.

```bash
putio-sync usage-stats show|enable|disable
```

### `crash-report`

List, show and open the crash reports kept next to the config file. The "What leaves
your machine" section says what a report holds and when anything is sent.

```bash
putio-sync crash-report list [--json]
putio-sync crash-report show ID
putio-sync crash-report open ID [--no-browser]
```

They need no config load or token. `open` prints the prefilled GitHub issue link and a link
that searches existing issues, and opens the issue link in your browser unless `--no-browser`.
Exit codes: 0 done, 1 no such report.

### `transfers add`

Add torrents to Put.io from files or magnet links.

```bash
putio-sync transfers add [OPTIONS] [SOURCES]...

Arguments:
  [SOURCES]...              Torrent files or magnet links to add

Options:
  --provider <NAME>         Use one provider: putio or real-debrid (see Choosing the provider)
  -w, --watch <PATHS>...    Watch directories for .torrent and .magnet files
  --parent-id <ID>          Parent folder ID for downloads [default: 0]
  -d, --daemon              Run in daemon mode (continuous watching)
  --interval <SECONDS>      Watch check interval [default: 60]
```

Examples:

```bash
# Add torrent from magnet link
putio-sync transfers add "magnet:?xt=urn:btih:..."

# Add torrent from file
putio-sync transfers add movie.torrent

# Add magnet from .magnet file
putio-sync transfers add movie.magnet

# Add multiple torrents and magnet files
putio-sync transfers add file1.torrent file2.magnet file3.torrent

# Watch directory for torrents and magnet files
putio-sync transfers add --watch ~/Downloads/torrents

# Watch multiple directories in daemon mode
putio-sync transfers add --watch ~/Downloads --watch /media/torrents --daemon
```

### `stat`

View download statistics.

```bash
putio-sync stat [OPTIONS]

Options:
  --by-extension            Show breakdown by file extension
  --since <DATE>            Show stats since date (e.g., "2025-01-01")
  --until <DATE>            Show stats until date
  -o, --output <FORMAT>     Output format: table, json [default: table]
```

Examples:

```bash
# View overall statistics
putio-sync stat

# View statistics by file extension
putio-sync stat --by-extension

# View statistics for a date range
putio-sync stat --since "2025-01-01" --until "2025-12-31"
```

### `search`

Search for releases through your own Prowlarr or Jackett (the Torznab feed set under
`[search]`). Lists size, seeders, age and indexer. It adds nothing: use Release search in
the web UI to add a result, where the release check runs first. See
[Release search](release-search.md).

```bash
putio-sync search <QUERY>... [OPTIONS]

Options:
  -n, --limit <N>   Most results to list (1 to 100; the config's limit when left out)
      --json        Print JSON instead of a table
```

```bash
putio-sync search ubuntu 24.04
putio-sync search --json "big buck bunny" | jq '.[] | select(.seeders > 10)'
```

### `history`

View download and delete history.

```bash
putio-sync history [OPTIONS]

Options:
  --action <ACTION>         Filter by action: downloaded, deleted
  --since <DATE>            Show history since date
  --until <DATE>            Show history until date
  -n, --limit <N>           Limit number of results [default: 50]
  --offset <N>              Offset for pagination [default: 0]
  -o, --output <FORMAT>     Output format: table, json, csv [default: table]
```

Examples:

```bash
# View recent history
putio-sync history

# View only downloads
putio-sync history --action downloaded

# View history for a specific date range
putio-sync history --since "2025-01-01" --limit 100

# Export history to CSV
putio-sync history --output csv > history.csv
```
