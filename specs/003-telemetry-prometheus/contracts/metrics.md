# Contract: Metrics Endpoint

## Endpoint

- `GET http://<bind><path>`. The default is `http://0.0.0.0:9742/metrics`.
- The response is `200` with `Content-Type: text/plain; version=0.0.4; charset=utf-8`, in
  the Prometheus text exposition format.
- Any other path gets `404`, and any other method gets `405`.
- There is no auth (clarification Q2). The endpoint never returns Put.io data, tokens,
  file names, ids, paths or URLs.
- It answers in under 1 s while downloads run (SC-002).
- The same listener and output are used in `daemon` and `server` modes (clarification Q5).

## Families

H = histogram. API buckets (s): 0.05, 0.1, 0.25, 0.5, 1, 2.5, 5, 10, 30. Download
buckets (s): 1, 5, 15, 60, 300, 900, 1800, 3600, 7200. Sync buckets (s): 1, 5, 15, 30,
60, 120, 300, 600.

### Put.io API

| Name | Type | Labels | Meaning |
|---|---|---|---|
| `putio_sync_api_requests_total` | counter | `operation`, `outcome` | Each HTTP attempt to Put.io, retries included; `outcome` is `success`, `client_error`, `rate_limited`, `unauthorized`, `server_error` or `network_error` |
| `putio_sync_api_rate_limit` | gauge | — | Put.io request quota from the last `X-RateLimit-Limit` header |
| `putio_sync_api_rate_limit_remaining` | gauge | — | Requests left, from the last `X-RateLimit-Remaining` header |
| `putio_sync_api_retries_total` | counter | `reason` | Each retry scheduled by the retry policy |
| `putio_sync_api_request_duration_seconds` | H | — | Latency of each attempt |
| `putio_sync_api_operation_duration_seconds` | H | `operation` | **detailed only.** Latency per operation |

### Sync runs

| Name | Type | Labels | Meaning |
|---|---|---|---|
| `putio_sync_sync_runs_total` | counter | `result` | Completed sync runs |
| `putio_sync_sync_failures_total` | counter | `reason` | Failed sync runs: `auth`, `network`, `rate_limited`, `database`, `other` |
| `putio_sync_sync_duration_seconds` | H | — | Duration of each sync run |
| `putio_sync_last_sync_duration_seconds` | gauge | — | Duration of the latest run |
| `putio_sync_last_success_timestamp_seconds` | gauge | — | Unix time the last successful run finished; absent until the first one |
| `putio_sync_last_sync_files` | gauge | `kind` | Counts from the latest run |
| `putio_sync_files_blocked_total` | counter | — | Files blocked or skipped by a folder rule or the blocked-extension list (warned once per file id) |
| `putio_sync_rule_decisions_total` | counter | `decision` (blocked, skipped, deleted) | Folder rule decisions (feature 009) |

### Queue and downloads

| Name | Type | Labels | Meaning |
|---|---|---|---|
| `putio_sync_queue_items` | gauge | `state` | Queue rows by state, refreshed every 15 s and at startup |
| `putio_sync_downloads_active` | gauge | — | Downloads in progress |
| `putio_sync_download_workers` | gauge | — | Configured worker count |
| `putio_sync_downloads_completed_total` | counter | — | Downloads verified and renamed into place |
| `putio_sync_downloads_failed_total` | counter | `reason` | Downloads that ended in failure |
| `putio_sync_download_retries_total` | counter | `reason` | Retries inside a download: `network`, `timeout`, `stall`, `server_error` |
| `putio_sync_downloaded_bytes_total` | counter | — | Bytes written to disk; `rate()` gives throughput |
| `putio_sync_download_duration_seconds` | H | — | Time per completed download |
| `putio_sync_transfers_stalled` | gauge | — | Put.io transfers stalled at the last check (feature 007) |
| `putio_sync_setup_required` | gauge | — | 1 while the daemon waits in setup mode (feature 013) |
| `putio_sync_pipeline_items` | gauge | `stage`, `state` | Active transfers by stage (`putio`, `nas`) and state, set every 10 s (feature 039, `daemon` only) |
| `putio_sync_pipeline_actions_total` | counter | `action` | Pause, hold and resume actions on active transfers (feature 039) |
| `putio_sync_nas_downloads_paused` | gauge | — | 1 while the Pause NAS downloads switch is on (feature 039) |
| `putio_sync_worker_state` | gauge | `worker` | **detailed only.** 0 idle, 1 downloading |
| `putio_sync_worker_inflight_bytes` | gauge | `worker` | **detailed only.** Bytes written so far for the current file |

### Watch folder

| Name | Type | Labels | Meaning |
|---|---|---|---|
| `putio_sync_watch_scans_total` | counter | — | Watch-folder scans |
| `putio_sync_watch_uploads_total` | counter | — | Torrent/magnet files uploaded to Put.io |
| `putio_sync_watch_cleanups_total` | counter | — | Already-uploaded files cleaned up |
| `putio_sync_watch_invalid_total` | counter | — | Invalid files (warned once) |
| `putio_sync_watch_cleanup_failures_total` | counter | — | Cleanup (delete/archive) failures |

### Database, disk, process

| Name | Type | Labels | Meaning |
|---|---|---|---|
| `putio_sync_db_errors_total` | counter | `operation` | Database errors |
| `putio_sync_disk_free_bytes` | gauge | — | Free space for the download folder; absent if unreadable |
| `putio_sync_disk_total_bytes` | gauge | — | Size of the download folder's filesystem; absent if unreadable |
| `putio_sync_start_time_seconds` | gauge | — | Process start, Unix seconds |
| `putio_sync_build_info` | gauge (=1) | `version`, `commit` | Build identity |

### Web UI usage and errors (feature 072)

Counted only when the user answered yes to usage stats. `page`, `section` and `feature` come from fixed lists and start at 0. `file` is the name of a shipped UI script or `other`; the errors family has no series until an error is counted. Turning usage stats off or clearing the data sets all four back to 0.

| Name | Type | Labels | Meaning |
|---|---|---|---|
| `putio_sync_ui_page_views_total` | counter | `page` | Web UI pages opened |
| `putio_sync_ui_settings_saved_total` | counter | `section` | Settings sections saved |
| `putio_sync_ui_features_used_total` | counter | `feature` | Web UI features used |
| `putio_sync_ui_errors_total` | counter | `kind` (`load`, `uncaught`, `rejection`, `api`), `file` | Web UI errors |

### DLNA media server (feature 022)

| Name | Type | Labels | Meaning |
|---|---|---|---|
| `putio_sync_dlna_up` | gauge | — | 1 while the media server is running |
| `putio_sync_dlna_streams_active` | gauge | `root_kind` (`local`, `putio`) | Streams being sent to players |
| `putio_sync_dlna_bytes_sent_total` | counter | `root_kind` | Media bytes sent to players |
| `putio_sync_dlna_requests_total` | counter | `kind` (`ssdp`, `description`, `browse`, `stream`, `other`), `result` (`ok`, `refused`, `error`) | Requests answered |

Label values are listed in [data-model.md](../data-model.md#closed-label-sets).

## Invariants (tested)

1. Every family above is present after one scrape at `basic`. Exceptions: the two
   detailed-only families, and `last_success_timestamp`/disk gauges in their documented
   "absent" cases.
2. At `basic`, no series carries a `worker` label, and no `operation` label appears on
   duration histograms.
3. Every label value in the full output belongs to its closed set (SC-006).
4. The configured token appears nowhere in the output. No label value contains a URL (`://`),
   `/`, or any file name used in the test fixtures (SC-006).
5. Counters never decrease within one process.

## Questions → queries (SC-001)

| Question | Query |
|---|---|
| Syncs failed last week | `increase(putio_sync_sync_runs_total{result="failure"}[7d])` |
| Retries and why | `sum by (reason) (increase(putio_sync_api_retries_total[1d]))` |
| Pending and moving? | `putio_sync_queue_items{state="pending"}` and `increase(putio_sync_downloads_completed_total[1h])` |
| Executables blocked | `increase(putio_sync_files_blocked_total[7d])` |
| Watch cleanups | `increase(putio_sync_watch_cleanups_total[7d])` |
| DB errors | `increase(putio_sync_db_errors_total[1d])` |
