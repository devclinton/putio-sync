## Metrics

Both `daemon` and `server` modes serve Prometheus metrics at
`http://0.0.0.0:9742/metrics` by default, in the text exposition format. The listener
starts even when no Put.io token is set. If the port can't be bound, one error is logged
and putio-sync keeps running without metrics.

```toml
[metrics]
enabled = true          # PUTIO_SYNC_METRICS_ENABLED
bind = "0.0.0.0:9742"   # PUTIO_SYNC_METRICS_BIND
path = "/metrics"       # PUTIO_SYNC_METRICS_PATH
detail = "basic"        # PUTIO_SYNC_METRICS_DETAIL: basic | detailed
```

> **No auth.** Anything that can reach the port can read the metrics. They never contain
> tokens, file names, ids, paths or URLs, but keep the port on a trusted network. When it
> listens on a non-loopback address (the default `0.0.0.0` is one), the log says so with a
> warning at start. To scrape from the same host only, set `bind = "127.0.0.1:9742"`; the
> default stays `0.0.0.0` so Docker port publishing keeps working.

`detailed` adds per-operation API latency and per-worker series. Counters reset when the
process restarts, so query them with `increase()` or `rate()`. In Docker, publish the
port (`-p 9742:9742`).

### Verbosity

Logging and metrics detail are set in `config.toml` or by environment variables; the
variable wins when both are set.

| Variable | Setting | Allowed | Applies |
|---|---|---|---|
| `RUST_LOG` | `logging.level` + `module_filters` | any tracing `EnvFilter` directive | restart; while set, config level changes are ignored |
| `PUTIO_SYNC_LOG_FORMAT` | `logging.console_format` | `compact`, `pretty`, `json` | restart |
| `PUTIO_SYNC_METRICS_ENABLED` | `metrics.enabled` | `true`, `false`, `1`, `0` | restart |
| `PUTIO_SYNC_METRICS_BIND` | `metrics.bind` | `host:port` | restart |
| `PUTIO_SYNC_METRICS_PATH` | `metrics.path` | starts with `/` | restart |
| `PUTIO_SYNC_METRICS_DETAIL` | `metrics.detail` | `basic`, `detailed` | restart |

The variables are read at startup. Under `daemon`, the `[metrics]` settings in the config
file apply live when no variable overrides them: turning metrics on or off, a new `bind`
list, `path` or `detail` takes effect as soon as the file or a save is applied.

`logging.level` and `logging.module_filters` in the config file are live: putio-sync checks
the file every 10 s and logs `Log level changed old=info new=debug source=Config`. An invalid
level logs `Log level not changed` once and keeps the current one. An invalid value at
startup, in the file or the environment, stops putio-sync with
`invalid <setting> '<value>': expected one of <allowed>`.

The effective settings are logged at startup:

```text
Log level level=info source=Config format=compact format_source=Config
Metrics enabled bind=0.0.0.0:9742 path=/metrics detail=basic source=Config
```

### Metric families

H = histogram.

| Name | Type | Labels | Meaning |
|---|---|---|---|
| `putio_sync_api_requests_total` | counter | `operation`, `outcome` | Each HTTP attempt to Put.io, retries included; `outcome` is `success`, `client_error`, `rate_limited` (429), `unauthorized` (401/403), `server_error` or `network_error` |
| `putio_sync_api_rate_limit` | gauge | — | Put.io request quota from the last `X-RateLimit-Limit` header (absent until Put.io sends one) |
| `putio_sync_api_rate_limit_remaining` | gauge | — | Requests left, from the last `X-RateLimit-Remaining` header |
| `putio_sync_api_retries_total` | counter | `reason` | Each retry scheduled by the retry policy |
| `putio_sync_api_request_duration_seconds` | H | — | Latency of each attempt |
| `putio_sync_api_operation_duration_seconds` | H | `operation` | **detailed only.** Latency per operation |
| `putio_sync_sync_runs_total` | counter | `result` | Completed sync runs |
| `putio_sync_sync_failures_total` | counter | `reason` | Failed sync runs: `auth`, `network`, `rate_limited`, `database`, `other` |
| `putio_sync_sync_duration_seconds` | H | — | Duration of each sync run |
| `putio_sync_last_sync_duration_seconds` | gauge | — | Duration of the latest run |
| `putio_sync_last_success_timestamp_seconds` | gauge | — | Unix time the last successful run finished; absent until the first one |
| `putio_sync_last_sync_files` | gauge | `kind` | Counts from the latest run |
| `putio_sync_files_blocked_total` | counter | — | Files blocked or skipped by a folder rule or the blocked-extension list (once per file id) |
| `putio_sync_rule_decisions_total` | counter | `decision` | Folder rule decisions: `blocked`, `skipped`, `deleted` (from Put.io), `streamed` (kept on Put.io) |
| `putio_sync_stream_mp4_requests_total` | counter | `result` | MP4 versions asked of Put.io for streamed files: `requested`, `ready`, `gone`, `failed` |
| `putio_sync_organise_moves_total` | counter | `kind`, `result` | Moves on Put.io: `kind` is `tv` or `movie`; `result` is `planned`, `applied`, `undone`, `failed` |
| `putio_sync_sync_in_progress` | gauge | — | 1 while a sync run is in progress, else 0 |
| `putio_sync_queue_items` | gauge | `state` | Queue rows by state, refreshed every 15 s and at startup |
| `putio_sync_downloads_active` | gauge | — | Downloads in progress |
| `putio_sync_download_workers` | gauge | — | Configured worker count |
| `putio_sync_download_bandwidth_limit_bytes_per_second` | gauge | — | The download limit in force: `+Inf` unlimited, 0 paused |
| `putio_sync_download_bandwidth_override` | gauge | — | 1 while **Pause 1 h** or **Slow 1 h** is in force, else 0 |
| `putio_sync_download_folder_held` | gauge | `reason` | 1 for the reason every download is held because of the download folder (`missing`, `marker`, `unwritable`, `timeout`); all 0 while it is available |
| `putio_sync_verify_total` | counter | `trigger`, `method`, `result` | Download checks: `trigger` is `download` or `run`, `method` is `crc32`, `size` or `none`, `result` is `passed` or `failed` |
| `putio_sync_verify_redownloads_total` | counter | `trigger` | Files downloaded again (or queued to be) after a mismatch |
| `putio_sync_verify_run_files_total` | counter | `result` | Files a verify run classed: `verified`, `mismatch`, `missing`, `not_on_putio`, `busy`, `unreadable`, `not_checked` |
| `putio_sync_verify_read_bytes_total` | counter | — | Bytes read back from disk to check files |
| `putio_sync_verify_run_active` | gauge | — | 1 while a verify run is going, else 0 |
| `putio_sync_downloads_completed_total` | counter | — | Downloads verified and renamed into place |
| `putio_sync_downloads_failed_total` | counter | `reason` | Downloads that ended in failure |
| `putio_sync_download_retries_total` | counter | `reason` | Retries inside a download: `network`, `timeout`, `stall`, `server_error` |
| `putio_sync_downloaded_bytes_total` | counter | — | Bytes written to disk; `rate()` gives throughput |
| `putio_sync_download_duration_seconds` | H | — | Time per completed download |
| `putio_sync_existing_files_total` | counter | `outcome` | A file already at its path: `skipped`, `resumed`, `restarted`, `overwritten`, `saved_as`, `refused` |
| `putio_sync_worker_state` | gauge | `worker` | **detailed only.** 0 idle, 1 downloading |
| `putio_sync_worker_inflight_bytes` | gauge | `worker` | **detailed only.** Bytes written so far for the current file |
| `putio_sync_watch_scans_total` | counter | — | Watch-folder scans |
| `putio_sync_watch_uploads_total` | counter | — | Torrent/magnet files uploaded to Put.io |
| `putio_sync_watch_cleanups_total` | counter | — | Already-uploaded files cleaned up |
| `putio_sync_watch_invalid_total` | counter | — | Invalid files (warned once) |
| `putio_sync_watch_cleanup_failures_total` | counter | — | Cleanup (delete/archive) failures |
| `putio_sync_empty_folder_runs_total` | counter | `trigger`, `result` | Finished Put.io empty-folder cleanup runs; dry runs not counted |
| `putio_sync_empty_folders_deleted_total` | counter | — | Empty folders removed from Put.io, nested ones included |
| `putio_sync_empty_folder_delete_failures_total` | counter | — | Empty-folder deletes that failed |
| `putio_sync_empty_folder_last_success_timestamp_seconds` | gauge | — | Unix time of the last successful cleanup run; absent until the first |
| `putio_sync_putio_storage_size_bytes` | gauge | — | Put.io account storage size |
| `putio_sync_putio_storage_used_bytes` | gauge | — | Put.io account storage in use |
| `putio_sync_storage_free_runs_total` | counter | `trigger`, `result` | Finished Put.io free-up runs; previews not counted |
| `putio_sync_storage_freed_files_total` | counter | — | Files deleted from Put.io to free space |
| `putio_sync_storage_freed_bytes_total` | counter | — | Bytes deleted from Put.io to free space |
| `putio_sync_tailscale_identity_total` | counter | `via` (serve, whois), `result` (allowed, refused) | Requests that claimed a Tailscale identity (feature 036) |
| `putio_sync_db_errors_total` | counter | `operation` | Database errors |
| `putio_sync_disk_free_bytes` | gauge | — | Free space for the download folder; absent if unreadable |
| `putio_sync_disk_total_bytes` | gauge | — | Size of the download folder's filesystem; absent if unreadable |
| `putio_sync_transfers_stalled` | gauge | — | Put.io transfers with no new bytes for `[transfers] stall_threshold_hours` (`daemon` only) |
| `putio_sync_transfers_given_up_total` | counter | `action` (arr_failed, readded, cancelled, notified, failed) | Stalled transfers acted on after `[transfers] give_up_after_days`; `failed` is an action the provider or app refused (`daemon` only) |
| `putio_sync_pipeline_items` | gauge | `stage` (putio, nas), `state` | Items on the Active page by stage and state (`daemon` only) |
| `putio_sync_pipeline_actions_total` | counter | `action` (pause, hold, resume) | Pause and resume actions on Active items |
| `putio_sync_subtitles_saved_total` | counter | `source` (putio_embedded, putio_folder, opensubtitles, os_hash, os_ids, os_name, transcribed), `language` | Subtitles saved next to videos |
| `putio_sync_subtitles_skipped_total` | counter | `reason` (below_threshold, quota, no_result, no_ids, no_name, not_configured) | Wanted subtitles that OpenSubtitles did not fill |
| `putio_sync_opensubtitles_requests_total` | counter | `endpoint` (search, download, login), `result` (ok, rate_limited, quota, error) | Calls to the OpenSubtitles API |
| `putio_sync_subtitles_transcribed_seconds_total` | counter | — | Seconds of audio sent to the transcription server |
| `putio_sync_nas_downloads_paused` | gauge | — | 1 while the Pause local downloads switch is on, else 0 |
| `putio_sync_doctor_check_status` | gauge | `check` | Doctor check result: 0 ok, 1 warning, 2 problem, -1 skipped (`daemon` only) |
| `putio_sync_doctor_check_items` | gauge | `check` | Items the check found at its last run |
| `putio_sync_doctor_last_run_timestamp_seconds` | gauge | — | Unix time the last doctor run finished; absent until the first |
| `putio_sync_doctor_last_run_duration_seconds` | gauge | — | Duration of the last doctor run |
| `putio_sync_arr_rpc_requests_total` | counter | `method`, `outcome` | Transmission RPC and qBittorrent API requests from Radarr/Sonarr and other tools; `outcome` is `ok`, `error` or `auth_failed` |
| `putio_sync_arr_items` | gauge | `state` | Radarr/Sonarr items by state: `putio`, `local`, `done`, `failed` |
| `putio_sync_arr_blocklist_total` | counter | `outcome` | Calls asking Radarr/Sonarr to blocklist a failed release: `ok`, `not_found`, `error` |
| `putio_sync_arr_path_mapping_total` | counter | `result` | Remote Path Mappings changed by setup: `created`, `updated`, `removed`, `failed` |
| `putio_sync_precheck_total` | counter | `source`, `stage`, `outcome` | Release checks: `source` is `torrent`, `url`, `magnet`, `watch_torrent`, `watch_magnet`; `stage` is `before` (Put.io) or `putio`; `outcome` is `passed`, `rejected`, `unknown` |
| `putio_sync_precheck_avoided_bytes_total` | counter | `stage` | Bytes in the file lists of rejected releases |
| `putio_sync_precheck_cache_lookups_total` | counter | `cache`, `result` | Magnet cache requests by cache host: `found`, `not_found`, `timeout`, `wrong_hash`, `error` |
| `putio_sync_precheck_cache_lookup_seconds` | H | — | Time to look one magnet up across the caches |
| `putio_sync_precheck_fallback_total` | counter | `result` | Magnets sent to Put.io unchecked, by how the check there went: `passed`, `rejected` |
| `putio_sync_precheck_fallback_putio_bytes_total` | counter | — | Bytes Put.io fetched for unchecked magnets that were then rejected |
| `putio_sync_release_flags_total` | counter | `kind` | Operator flags: `fake`, `not_fake` |
| `putio_sync_events_total` | counter | `type` | Events put on the internal event bus |
| `putio_sync_hook_runs_total` | counter | `hook`, `event`, `result` | Hook runs: `success`, `failure`, `timeout` |
| `putio_sync_hook_run_duration_seconds` | H | `hook` | Duration of each hook run, retries included |
| `putio_sync_hook_events_dropped_total` | counter | `hook` | Events dropped because the hook's queue was full |
| `putio_sync_plugin_runs_total` | counter | `plugin`, `event`, `result` | Plugin calls (an event type, `tick`, `init`, `action`, `health`, `item`, `config_changed` or `unload`): `success`, `failure`, `timeout` |
| `putio_sync_plugin_run_duration_seconds` | H | `plugin` | Duration of each plugin call |
| `putio_sync_plugin_events_dropped_total` | counter | `plugin` | Events dropped because the plugin's queue was full |
| `putio_sync_plugin_counter_total` | counter | `plugin`, `name` | A plugin's own counts, such as the media plugins' `refreshes`, `folders_grouped`, `skipped` and `refresh_failures` |
| `putio_sync_update_checks_total` | counter | `result` (ok, not_modified, error, rate_limited) | Update checks against GitHub Releases (feature 055) |
| `putio_sync_update_available` | gauge | — | 1 while a newer release is known, else 0 |
| `putio_sync_update_attempts_total` | counter | `kind` (patch, full, installer), `result` (done, failed, rolled_back) | Self-update attempts |
| `putio_sync_update_verify_failures_total` | counter | `stage` (signature, download, binary) | Updates stopped by a failed signature or hash check |
| `putio_sync_log_lines_dropped_total` | counter | `reason` | Log lines the Logs page never showed: `evicted` (pushed out of memory), `lagged` (a live view fell behind) |
| `putio_sync_start_time_seconds` | gauge | — | Process start, Unix seconds |
| `putio_sync_build_info` | gauge (=1) | `version`, `commit` | Build identity |
| `putio_sync_process_cpu_seconds_total` | counter | — | CPU time used (user + system); `rate()` gives cores in use |
| `putio_sync_process_resident_memory_bytes` | gauge | — | Memory in use (RSS) |
| `putio_sync_process_virtual_memory_bytes` | gauge | — | Memory reserved (virtual size) |
| `putio_sync_process_threads` | gauge | — | OS threads |
| `putio_sync_process_open_fds` | gauge | — | Open files and sockets |
| `putio_sync_process_max_fds` | gauge | — | Soft open-file limit; absent when unlimited |
| `putio_sync_process_disk_read_bytes_total` | counter | — | Bytes read from storage |
| `putio_sync_process_disk_written_bytes_total` | counter | — | Bytes written to storage |

The `putio_sync_process_*` figures are read from `/proc` at each scrape, so they exist on
Linux only (including the Docker image). Elsewhere they are absent, and putio-sync logs one
warning, `Process metrics unavailable`, at the first scrape. A figure the kernel hides, such
as disk I/O in some containers, is left out on its own.

Label values are fixed sets, listed in
[specs/003-telemetry-prometheus/data-model.md](../../../specs/003-telemetry-prometheus/data-model.md#closed-label-sets).

### Useful queries

| Question | Query |
|---|---|
| Syncs failed last week | `increase(putio_sync_sync_runs_total{result="failure"}[7d])` |
| Retries and why | `sum by (reason) (increase(putio_sync_api_retries_total[1d]))` |
| Pending and moving? | `putio_sync_queue_items{state="pending"}` and `increase(putio_sync_downloads_completed_total[1h])` |
| Executables blocked | `increase(putio_sync_files_blocked_total[7d])` |
| Watch cleanups | `increase(putio_sync_watch_cleanups_total[7d])` |
| DB errors | `increase(putio_sync_db_errors_total[1d])` |
| Transfers stuck | `putio_sync_transfers_stalled > 0` |
| Doctor problems | `putio_sync_doctor_check_status == 2` |
| Fakes rejected this week | `sum(increase(putio_sync_precheck_total{outcome="rejected"}[7d]))` |
| Caches failing | `sum by (cache, result) (increase(putio_sync_precheck_cache_lookups_total{result!="found"}[1d]))` |
| CPU in use (cores) | `rate(putio_sync_process_cpu_seconds_total[5m])` |
| Memory in use | `putio_sync_process_resident_memory_bytes` |

### Grafana dashboard

[`packaging/grafana/putio-sync-resources.json`](../../../packaging/grafana/putio-sync-resources.json)
is a `putio-sync resources` dashboard: CPU, memory in use and reserved, threads, open
files against the limit, disk read and write, and uptime, with restarts and new builds
marked, next to downloads and syncs. Import it in Grafana (Dashboards → New → Import)
and pick your Prometheus data source. Every query filters on `app="putio-sync"` and a
`host` variable, so give the scrape job those labels:

```yaml
- job_name: putio_sync
  static_configs:
    - targets: ["<nas>:9742"]
      labels: {app: "putio-sync", host: "<nas>"}
```

The "Use by activity" row and the per-MB/s panel read 5-minute recording rules
(`putio_sync:*:*5m`, feature 041) and stay empty without them; the other panels need
only the raw scrape.

### Long-term archive

Prometheus keeps what it scrapes for a limited time. `putio-sync archive` keeps the
5-minute resource series, a copy of the download database and a usage summary in a folder
you control, so a year of CPU, memory and download history survives. It is a one-shot
command: run it from cron or the Unraid User Scripts plugin; the daemon does not need to
stop.

```bash
putio-sync archive metrics --prometheus http://192.168.1.60:9090   # one file per finished UTC day
putio-sync archive db                                              # a copy of .putiosync.db
putio-sync archive summary --prometheus http://192.168.1.60:9090   # CSV and text usage report
```

| Command | Saves | Where (under the archive folder) |
|---|---|---|
| `metrics` | the `putio_sync:*:*5m` recording rules of each finished UTC day not yet saved, as gzipped OpenMetrics (288 points a day; short days are marked `partial`; days without data are retried next run) | `metrics/putio-sync-metrics-<day>.om.gz` |
| `db` | a consistent snapshot of the database (`VACUUM INTO`, safe while the daemon runs), once per day | `db/putio-sync-db-<day>.sqlite.gz` |
| `summary` | downloads, bytes, speed, and, with `--prometheus`, CPU and memory by activity per day and month | `summary/usage-daily.csv`, `usage-monthly.csv`, `usage-latest-month.txt` |

The folder is `--dir` or `PUTIO_SYNC_ARCHIVE_DIR`, by default `archive` next to the config
file (`/config/archive` in Docker). `--prometheus` can also be set with
`PUTIO_SYNC_ARCHIVE_PROMETHEUS_URL`; `--instance` (`PUTIO_SYNC_ARCHIVE_INSTANCE`) picks the
scrape target when Prometheus has more than one `app="putio-sync"` instance.
`--keep-days N` (`PUTIO_SYNC_ARCHIVE_KEEP_DAYS`) deletes archive files older than N days;
without it nothing is deleted, and only files the command wrote are ever removed.
`--require-manifest` refuses to run when the folder has no `manifest.jsonl`, which stops a
share that failed to mount from silently filling the wrong disk. Files are written to a
temp name and renamed, so a crash leaves no half-written archive. No token is read or
printed. Exit codes: 0 done, 1 bad arguments or config, 2 Prometheus, 3 database, 4
archive folder.

**Unraid.** Install the User Scripts plugin, add a script with the contents of
[`scripts/archive/unraid-user-script.sh`](../../../scripts/archive/unraid-user-script.sh) (set `P`
to your Prometheus address) and schedule it as Custom `30 3 * * *`. It saves metrics and the
summary daily and the database on Mondays. Run the three commands once by hand first (the
script passes `--require-manifest`, which needs the first run to have created the folder
and manifest).

**Restore** a day into a Prometheus you run yourself with promtool:

```bash
gunzip -k metrics/putio-sync-metrics-2026-11-01.om.gz
promtool tsdb create-blocks-from openmetrics metrics/putio-sync-metrics-2026-11-01.om ./data
# move the blocks into Prometheus's data directory and restart it
```

To restore the database, `gunzip` the `db/` file and use it as `.putiosync.db` next to the
config file (or at `[database] path`) with the daemon stopped.
