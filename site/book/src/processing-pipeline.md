## Processing pipeline

A download can pass through your own steps before it counts as finished. Give a hook a
`stage` and it becomes a step instead of an event hook: `pre_download` runs before the
files start and holds the transfer until it passes, `pre_processing` and `post_processing`
run once the files are on the NAS. The Active page shows each item's steps and their
attempts, with Retry and Skip for a failed one.

```toml
[[hooks]]
name = "tidy"
stage = "post_processing"        # pre_download, pre_processing or post_processing
command = ["/config/hooks/tidy.sh"]
required = true                  # a failure waits for you; false retries, then warns
categories = ["sonarr"]          # empty runs for every item
timeout_secs = 120

[pipeline]
concurrency = 2                  # items running steps at once, 1 to 16
optional_retries = [60, 300, 600]   # seconds before each retry of an optional step
staging = "auto"                 # auto, on or off
history_days = 30                # days History keeps a finished item's steps
```

- **Radarr and Sonarr import only finished items.** While an item still has a step to
  run, the download client reports it as 99% downloaded, so they wait.
- **Watch folders stage.** A watch-folder download is built in `.putio-sync-staging` next to
  where it will live and moved into place with one rename after its last step. The
  folders must be on one filesystem; a save that would break that is refused. An existing
  item of the same name becomes `<name> (2)`.
- **A hold pauses it.** Holding a transfer pauses its steps between steps; releasing goes on.
- **No steps, no change.** With no `stage` hooks nothing is held back, staged or renamed.
- **History keeps the steps.** A downloaded file's row on History has a Steps button while
  its item is kept, `history_days` after it finished. The output of each step is kept for
  `[transfers] finished_retention_hours` (a day by default), then cleared.

A step can also be a plugin: `plugin = "name"` in place of `command` or `url` calls that
plugin's `on_item(item, stage)`, which passes, skips (`pre_download`) or fails the step.
See [PLUGINS.md](../../../PLUGINS.md#pipeline-steps).

The hook's input, results and the `pipeline.step_failed`, `pipeline.completed` and
`pipeline.finished` events are in [EVENTS.md](../../../EVENTS.md#pipeline-step-hooks). Settings › Integrations edits the steps
and the pipeline settings.
