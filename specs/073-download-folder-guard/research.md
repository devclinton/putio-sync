# Research: Download folder guard (073)

Each entry: decision, rationale, alternatives considered. Code references are to `main`
at a55e4603.

## R1. Where the guard plugs in

**Decision**: A fourth gate in the existing 064 gates (`putio-sync-download/src/gates.rs`).
Add `Hold::Folder { reason }`, which takes priority over `Window` and `Space`. The shared
`RateLimiter` already asks `Gates::check` about once a second and treats any hold as a pause.
No worker claims a row, and running downloads wait in place. The queue and Active pages
already show the last hold through `waiting::rule_hold` (`manager.rs:3699`).

**Rationale**: this reuses the claim stop, the pause of running downloads, the waiting
reason and hot reload (`update_config` → `gates.set_rules`, `manager.rs:1066`). It adds no
new loop.

**Alternatives**: a separate check in the worker claim loop would have to duplicate the
pause of running downloads and the reason line. A queue-wide `nas_paused` flip would
overwrite the user's own Pause switch.

## R2. A check that cannot hang

**Decision**: `Gates::check` never touches the filesystem for the folder rule. A small
background task (one per manager) probes the folder every second on
`tokio::task::spawn_blocking`, inside a 3 s `tokio::time::timeout`. It stores the answer in
`Gates` with `set_folder(...)`. Only one probe runs at a time. If the last probe is still
running when the next tick comes, the probe counts as `TimedOut` and no second thread
starts.

Before the first probe nothing is held; `process_queue` awaits one probe before its first
claim instead (data-model.md), and the after-download and deferred deletes probe at once.

**Rationale**: `Gates::check` runs under the limiter's lock. A `stat` on a dead NFS or SMB
mount can block for minutes. The spec requires that a check which does not answer counts as
unavailable (edge case, FR-005).

**Alternatives**: calling the probe straight from `check` could hang the limiter. Watching
mounts with inotify is out of scope (spec Assumptions).

## R3. What one probe does (cost, SC-005)

**Decision**: each probe does, in order:
1. `metadata(dir)`: it must exist and be a directory, else `Missing`.
2. When the marker rule is on, `metadata(dir/.putio-sync-folder)`: it must be a file, else
   `NoMarker`.
3. A write test (create and remove `.putio-sync-probe-<pid>`, as Doctor does today in
   `checks/local.rs:28`): else `Unwritable`. This runs at start, on every change from held
   to available, and then at most once a minute. In between, the last write result is
   reused.

**Rationale**: two `stat` calls a second is negligible. A write every second would wake NAS
disks and churn snapshots.

## R4. Never create the download folder itself

**Decision**: a new helper, `putio_sync_core::path_utils::create_below(root, dir)`. It
returns an error when `root` is not an existing directory. Otherwise it creates only the
missing components of `dir` below `root`, one `create_dir` at a time, never
`create_dir_all` on `root`. It replaces:
- `manager.rs:1602`: `create_dir_all(&dir)`.
- `stream.rs:393`: `tokio::fs::create_dir_all(parent)`. It reaches the same root, so it gets
  the root passed through or uses the same helper.

A missing root at that point (it vanished between the gate check and the claim) fails the
file as transient and keeps the Put.io copy (FR-006).

`ensure_directory_exists` (`path_utils.rs:167`) is left alone for its other callers. A
test asserts that the daemon start path does not call it for `target_directory`.

**Rationale**: this closes the hole even if the gate is skipped or races, as defence in
depth for Constitution IV.

## R5. Every Put.io delete that depends on the local copy

Audit of `delete_files` callers:

| Path | Depends on the local copy? | Action |
|------|----------------------------|--------|
| After-download delete, `run_claimed` (`manager.rs`, uses `keep_remote` from fix 1/2) | yes | Probe now (R2 path, awaited with timeout). Not available → keep, log. |
| Deferred deletes, `daemon.rs:1109` → `DownloadManager::delete_remote` (`manager.rs:1472`) | yes | Same probe at the top of `delete_remote`. Not available → delete nothing; rows stay for the next tick. |
| CLI one-off `download --delete` (`cli/commands/download.rs:361`) | yes | Probe the target before the delete. |
| Storage free-up (033), `putio-sync-storage` `lib.rs:824` | yes | Already checks each local file's size before deleting. A missing mount fails that check, so it is safe. Add one test that proves it; no code change. |
| Empty-folder cleanup (`client/cleanup.rs`) | no (empty Put.io folders) | none |
| *arr fake / removal deletes (`arr/service.rs:1633,1921`) | no (user or *arr asked) | none |

The spec's FR-001 named "storage free-up". Per the table, it is already covered and gets
a test only.

## R6. Marker adoption on upgrade (FR-003)

**Decision**: at manager start, when the marker rule is on, the folder exists and has no
marker, look up recent completed download rows whose `local_path` is under
`target_directory`, newest first, at most 20. If any of those files exists on disk, write
the marker and log `info` "Marked <dir> as the download folder: it holds files putio-sync
downloaded". Otherwise hold with `NoMarker`.

**Rationale**: a real, mounted folder holds earlier downloads. An empty stand-in folder does
not. If the owner deleted or moved every file, they confirm once. The query is a bounded
read, run once at start.

## R7. Writing the marker

**Decision**: one function, `putio_sync_core::setup::write_folder_marker(dir)`. It writes a
short UTF-8 text explaining the file and saying not to delete it. It refuses to write when
`dir` does not exist. Callers:
- the setup wizard, when it saves (`core/setup.rs` `check_folder` with `create`, CLI
  `commands/setup.rs`, API `routes/setup.rs`);
- `putio-sync folder confirm [PATH]`;
- `POST /api/system/download-folder/confirm`, used by Settings and Doctor "Use this folder".

After writing, the manager is told to probe at once, so the hold ends without waiting a
tick.

## R8. Turning the marker off

**Decision**: `download.require_folder_marker` (bool, default `true`). Missing in an older
config means `true`; serde default, so the config format is unchanged and needs no
migration. It reaches `gates::Rules` like the other 064 settings and is hot reloaded. The
exists and writable rules have no switch (FR-011).

## R9. Events, metrics, logs

**Decision**:
- `EventType::DownloadFolderUnavailable` (`download_folder.unavailable`, `{ path, reason }`)
  and `EventType::DownloadFolderBack` (`download_folder.back`, `{ path, held_secs }`). They are emitted with `events::emit` from the probe task
  on the hold's start and end only. They are modelled on `LocalDiskLow` /
  `LocalDiskRecovered` and added to `core/src/events/schema.json`.
- A gauge, `putio_sync_download_folder_held{reason="missing|marker|unwritable|timeout"}`,
  1 for the reason in force and 0 for the others. It lives in `putio-sync-telemetry/src/download.rs`.
- One `warn` line when a hold starts and one `info` line when it ends, the way 064 logs.

## R10. Showing it (FR-008)

- **Queue and Active pages**: a new `waiting::code::FOLDER_HOLD = "folder_hold"` with the
  reason and path. `rule_hold` maps `Hold::Folder`. `ui/waiting.js` gets a case.
- **Status**: `GET /api/system/status` gains `download_folder: { state, reason?, path,
  since? }`. In `ui/pages/status.js`, `headline()` shows "Downloads held: the download
  folder is not available" as `bad`, with links to Doctor and **Check now**. It ranks below
  "Database unavailable" and above every other state.
- **CLI**: `putio-sync status` prints the same line. The JSON output gains the same object.
- **Doctor**: `checks/local.rs::download_dir` adds the marker rule. Its fix text names the
  three causes and the `folder confirm` command. Doctor's own write probe stays.
- **Check now**: `POST /api/system/download-folder/check` runs the probe at once and returns
  the new state.

## R11. Free-space reading (FR-012)

**Decision**: `free_bytes_of` (`manager.rs:337`) stops walking up to a parent on
`NotFound` and returns `None`. A missing folder is already a folder hold, which comes
first, so `None` here only keeps the last space state (`space_paused`, `download_window.rs:109`).

## R12. One-off CLI download into a named folder (`--download-dir`)

**Decision**: `putio-sync download --download-dir DIR` may still create `DIR` when the user typed
it on that command line, because that is explicit intent. The configured download folder
is never created. The marker rule does not apply to `--download-dir`. This refines the spec
assumption, which said the exists rule applies to the one-off command. The spec is
updated to match.

## R13. i18n and docs

- **i18n**: UI strings go in `ui/i18n/en.json`, and the other 34 languages are filled
  through the `atranslate` skill. CLI and Doctor strings go through `t!` and `msg!`, which
  already have catalogs.
- **Docs**: the docs gain a "Download folder guard" section in
  `site/book/src/configuration.md`, the key in `config-reference.md`, the Status line in
  `web-ui.md`, and the watch-folders note.
