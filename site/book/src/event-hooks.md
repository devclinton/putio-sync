## Event hooks

A hook runs a command or calls a webhook when something happens: a download finishes or
fails, a Put.io transfer is added, finishes or fails, a sync run ends, or Put.io storage
runs low. Each event goes as JSON (on stdin for a command, as the body for a webhook),
so a hook can be written in any language. Every type, field and example is in
[EVENTS.md](../../../EVENTS.md); the JSON Schema is at `GET /events/schema`.

```toml
[[hooks]]
name = "on-download"                    # letters, digits, - and _; used in logs and metrics
events = ["download.finished"]          # or "*" for every type
command = ["/config/hooks/on-download.py", "--verbose"]   # absolute program and arguments
env = { LIBRARY = "/data/media" }       # commands only
timeout_secs = 30                       # 1 to 600, default 30

[[hooks]]
name = "home-assistant"
events = ["download.finished", "storage.low"]
url = "https://ha.local:8123/api/webhook/putio"   # http or https; gets a POST
headers = { Authorization = "Bearer abc" }       # webhooks only
timeout_secs = 10
enabled = true                          # false keeps it without running it
```

[examples/hooks/on-download.py](../../../examples/hooks/on-download.py) is a small command hook.

Beyond downloads and transfers there are events for (feature 057):

- **An item being ready.** `pipeline.finished` is sent once per item when it leaves the
  pipeline (downloaded, subtitled, translated), with `result` `success`, `warnings` or
  `skipped`.
- **Trouble and its end.** `putio.unreachable` / `putio.recovered` (once per outage, after
  60 seconds of failed calls), `auth.expired` (Put.io refused the token),
  `storage.recovered`, `local_disk.low` / `local_disk.recovered` for the download folder's
  disk, `download_folder.unavailable` / `download_folder.back` when downloads are held
  because the download folder is missing or not the real one, and `arr.unreachable` /
  `arr.recovered` per Radarr or Sonarr server.
- **Each part of the work.** `sync.started`, `download.started`, `subtitles.found` /
  `subtitles.missing`, `translation.finished` / `translation.failed` and `cleanup.deleted`.
  `download.progress` is sent at most once per file per 10 seconds and only to a hook or
  plugin that lists it by name; `"*"` does not include it.
- **The daemon itself.** `daemon.started`, `daemon.stopping` and `config.changed`, which
  names the config sections that changed and never their values.
Settings › Integrations › Event hooks edits the same list and applies it at once; **Send test event**
sends one `hook.test` event to a hook and shows how it went. Mistakes are refused with
the hook and field named. Up to 32 hooks.

- **Never holds up a sync.** Each hook has its own queue and runs one event at a time,
  in order. A slow or failing hook only delays its own events; past 1 000 waiting, the
  oldest are dropped and counted.
- **Timeouts.** A command still running at `timeout_secs` is killed; a webhook attempt
  is cut off.
- **Retries.** A webhook that cannot be reached, times out, or answers 429 or 5xx is
  tried again after 5 s and 30 s. A command is not retried.
- **Output.** Each run is logged with its result, exit code or HTTP status, duration and
  the first 4 KB of output. `GET /hooks` and the settings page show the last 20 runs per
  hook.
- **Commands** run as the daemon's user, with a clean environment: `PATH`, `HOME`,
  `LANG`, `TZ`, the hook's `env`, and `PUTIO_SYNC_EVENT_TYPE`, `PUTIO_SYNC_EVENT_ID` and
  `PUTIO_SYNC_HOOK_NAME`. The Put.io and API tokens never reach them.
- **Secrets.** Header and env values are shown as `********` in the API, Settings and
  the export; a webhook URL is shown cut down (`https://ha.local:8123/api/…`) there and
  in every log line and error. Saving the masked value keeps the stored one. A hook's own
  header, env and URL secrets are masked in its output too, in case the far end echoes
  them. Put tokens in `headers` rather than the URL where the service allows it.

The doctor's Event hooks check reports a command hook whose program is missing or not
executable, and a hook whose last run failed in the last day.
