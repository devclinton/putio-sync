# Tasks: Download folder guard (073)

**Input**: [spec.md](spec.md), [plan.md](plan.md), [research.md](research.md) (R1–R13),
[data-model.md](data-model.md), [contracts/interfaces.md](contracts/interfaces.md),
[quickstart.md](quickstart.md)

**Tests**: required. Constitution III says behaviour changes start with a failing test.
Every test task below is written first and must fail before its implementation task.

**PRs** (plan.md Delivery): PR 1 = Phases 1–3. PR 2 = Phase 4. PR 3 = Phases 5–7. Each PR
passes `make ci` on its own and has its own CHANGELOG entry.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1–US4 from spec.md

---

## Phase 1: Setup

- [X] T001 Create branch `feat/073-download-folder-guard-1` for PR 1 (stacked on
  `fix/keep-remote-when-unrecorded` until #120 and #121 merge, then rebased onto `main`).
  Build nothing yet. Confirm `make ci` is green on the untouched branch, then run
  `cargo clean`.

---

## Phase 2: Foundational (blocks every story)

- [X] T002 [P] Add `FolderReason` in new `putio-sync-core/src/download_folder.rs`, exported
  from `putio-sync-core/src/lib.rs`. A closed enum `Missing | Marker | Unwritable | Timeout`
  with `as_str()` returning exactly `"missing" | "marker" | "unwritable" | "timeout"`,
  serde `rename_all = "snake_case"`, and a `MARKER_FILE: &str = ".putio-sync-folder"`
  const. Unit tests: the string values never change, and serde round-trips.
- [X] T003 [P] Test first, in `putio-sync-core/src/path_utils.rs`: `create_below(root,
  dir)`.
  - Errors when `root` is missing or not a directory, and creates nothing.
  - Creates `root/a/b` when `root` exists.
  - Errors when `dir` is not under `root`.
  - Is a no-op when `dir == root`.
  - Never calls `create_dir_all` on `root` (assert with a missing `root/..` chain).
- [X] T004 Implement `create_below` in `putio-sync-core/src/path_utils.rs` (R4). Walk the
  components of `dir` below `root` and call `std::fs::create_dir` for each missing one,
  treating `AlreadyExists` as fine. Export it from `putio-sync-core/src/lib.rs`.
- [X] T005 [P] Test first, in new `putio-sync-download/src/folder_guard.rs` (unit tests
  module): `probe(dir, require_marker, do_write) -> Result<(), FolderReason>` on tempdirs.
  - A missing path, or a path that is a file, is `Missing`.
  - No marker with `require_marker` on is `Marker`.
  - The marker is present (or the rule is off) and the folder is writable: `Ok`.
  - A read-only folder (Unix, `#[cfg(unix)]`) with `do_write` is `Unwritable`.
  - The probe file `.putio-sync-probe-<pid>` is removed after the write test.
- [X] T006 Implement `probe` in `putio-sync-download/src/folder_guard.rs` (R3). First
  `metadata(dir)`, then `metadata(dir/MARKER_FILE)` must be a regular file, then, when
  `do_write`, create and remove `.putio-sync-probe-<pid>`. Register the module in
  `putio-sync-download/src/lib.rs`.
- [X] T007 Add `probe_with_timeout(dir, require_marker, do_write) -> Result<(),
  FolderReason>` (async) in `putio-sync-download/src/folder_guard.rs`. It runs `probe` on
  `tokio::task::spawn_blocking` inside `tokio::time::timeout(3 s)`; a timeout or join error
  is `Timeout` (R2). Unit test with a probe that sleeps past the limit, using a test seam
  (an injected `Fn`).

**Checkpoint**: building blocks in place; nothing is wired yet.

---

## Phase 3: User Story 1, part A: never create the folder, never delete without it (P1) 🎯 MVP, PR 1

**Goal**: no write into a missing download folder and no Put.io delete while it is
unavailable, even without the hold.

**Independent test**: `cargo test -p putio-sync-download --test folder_guard`, the PR 1
cases.

- [X] T008 [US1] Test first, in new `putio-sync-download/tests/folder_guard.rs`. Copy the
  `Setup` helper style from `putio-sync-download/tests/remote_delete_guard.rs`: mockito
  Put.io, `delete_after_download: true`. Cases:
  - Download folder missing, queue one file, run the queue. `POST /files/delete` is
    expected 0 times, the download URL is expected 0 times, and
    `!target_directory.exists()` afterwards (SC-001).
  - Folder present: a file in `Movies/` downloads and `Movies/` is created (subfolders
    still work).
- [X] T009 [US1] In `putio-sync-download/src/manager.rs` near line 1602, replace
  `std::fs::create_dir_all(&dir)` with `create_below(&config.target_directory, &dir)`. A
  missing root returns a transient failure with `keep_remote: true` and the message
  "Download folder <path> is not available". It is not a permanent failure, so the row is
  retried (FR-006).
- [X] T010 [US1] In `putio-sync-download/src/stream.rs` around line 393, replace
  `tokio::fs::create_dir_all(parent)` with a check that `parent` exists (the manager created
  it in T009). If it is missing, return `DownloadError::IoError(NotFound, "download folder
  vanished")` rather than recreating it.
- [X] T011 [US1] Test first, in `putio-sync-download/tests/folder_guard.rs`: a deferred
  delete while the folder is missing. Insert a completed download row and call
  `DownloadManager::delete_remote(&[id])`. `POST /files/delete` is expected 0 times, the
  returned `RemoteDeletes` has the id in neither `deleted` nor `refused` (so the row is
  kept for the next tick), and there is one warn log.
- [X] T012 [US1] In `putio-sync-download/src/manager.rs` `delete_remote` (line 1472), call
  `probe_with_timeout(target_directory, require_marker=false, do_write=false)` first. On
  `Err`, warn "Put.io deletes wait: the download folder <path> is not available (<reason>)"
  and return an empty `RemoteDeletes`.
- [X] T013 [US1] In `putio-sync-download/src/manager.rs` `run_claimed`, the
  after-download delete: before the delete, run the same probe. On `Err`, keep the file
  (as `keep_remote`) and log the reason. Add a test in
  `putio-sync-download/tests/folder_guard.rs`: the folder is removed after the download
  finishes and before the delete (use a test hook or delete it in an `on_file_complete`
  progress callback), and 0 deletes are expected.
- [X] T014 [P] [US1] In `putio-sync-download/src/manager.rs` `free_bytes_of` (line 337),
  stop walking to the parent on `NotFound` and return `None` (R11). Update the doc comment
  above `gated_limiter`, which still says "measured through its nearest existing parent".
  Unit test: a missing folder gives `None`.
- [X] T015 [P] [US1] In `putio-sync-cli/src/commands/download.rs` around line 361, run the
  probe before `client.delete_files` when the folder came from config. When it came from
  `--download-dir`, the folder was just created by the user's command and the probe uses
  `require_marker=false` (R12). Keep the existing `create_dir_all` at line 242 only for an
  explicit `--download-dir`. When the folder came from config and is missing, exit with
  "Download folder <path> does not exist; it is not created automatically".
- [X] T016 [P] [US1] Test only, in `putio-sync-storage` (the existing tests module that
  covers `free` near `lib.rs:824`): with `download_dir` pointing at a missing folder, a
  free-up run deletes 0 files (R5).
- [X] T017 [US1] CHANGELOG.md, under Unreleased `### Fixed`: "The download folder is no
  longer created when it is missing (for example an unmounted share), and nothing is
  deleted from Put.io while it is missing."
- [X] T018 [US1] Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D
  warnings` and `make ci`, then commit PR 1 with the putio-sync commit identity and no
  attribution lines. Then run `cargo clean`.

**Checkpoint**: the data loss is closed. Downloads into a missing folder fail and retry,
but a stand-in empty folder still downloads (Phase 4 adds the marker).

---

## Phase 4: User Story 1, part B + User Story 3: hold the queue, resume on its own (P1/P3), PR 2

**Goal**: claim nothing while the folder is unavailable (missing, no marker, unwritable,
timed out), and resume within the check interval with no restart.

**Independent test**: `cargo test -p putio-sync-download gates` and the PR 2 cases in
`tests/folder_guard.rs`.

- [X] T019 Create branch `feat/073-download-folder-guard-2` stacked on PR 1.
- [X] T020 [P] [US1] In `putio-sync-core/src/config.rs`, add `DownloadConfig`
  `require_folder_marker: bool` with `#[serde(default = "default_true")]` (default
  `true`, data-model.md), to `Default` (line ~1325) and the test fixture (line ~3453).
  Add it to `config.example.toml` under `[download]` with the comment from data-model.md.
  Test: an old TOML without the key loads as `true`.
- [X] T021 [US1] Test first, in `putio-sync-download/src/gates.rs` tests:
  - `set_folder(Some(Marker))` makes `check` return `Hold::Folder { reason: Marker }`,
    even inside a closed window or a space pause ("Priority: `Folder` > `Window` >
    `Space`").
  - `set_folder(None)` clears it.
  - A change of reason keeps `since`.
- [X] T022 [US1] In `putio-sync-download/src/gates.rs`:
  - Add `Hold::Folder { reason: FolderReason }`.
  - Add `Rules.require_marker` (filled from `require_folder_marker` in `gate_rules`,
    `manager.rs:119`).
  - Add `FolderState { reason, since, last_write_ok_at, probing }` to `Inner`, with
    `set_folder(Option<FolderReason>) -> Transition`, where `Transition` is
    `None | Began(r) | Changed(r) | Ended(held_secs)`.
  - Add `folder() -> (Option<FolderReason>, Option<DateTime<Utc>>)`.
  - `check` puts the folder first.
  - The initial state is `held(missing)` until the first probe (data-model.md).
  - Built differently: `FolderState { reason, since, probed }`; nothing is held before the
    first probe, and `process_queue` awaits one before its first claim. The write-test
    time and the busy flag live in `FolderGuard` (data-model.md, updated).
- [X] T023 [US1] In `putio-sync-download/src/folder_guard.rs`, add
  `spawn_probe_task(gates, rules_rx/config handle) -> JoinHandle`. Every 1 s it runs
  `probe_with_timeout`:
  - If the last probe is still running, the tick is `Timeout` and no new probe starts.
  - The write test runs at start, on a held→available change, and when
    `last_write_ok_at` is older than 60 s (R3).
  - It calls `gates.set_folder` and acts on the `Transition` (T026).
  - It probes at once when `set_rules` changes `dir` or `require_marker` (hot reload),
    through a `tokio::sync::Notify`.
  - Built as `FolderGuard` (`probe_now`, `ensure_probed`, `spawn` with a `Weak` so the
    task ends with the manager); `update_config` probes at once.
- [X] T024 [US1] In `putio-sync-download/src/manager.rs`, start the probe task in the
  manager constructor next to `gated_limiter` (line ~327). Stop it on drop or shutdown the
  way other manager tasks stop. Skip it in stream mode.
- [X] T025 [US1] Test first, then implement marker adoption (R6) in
  `putio-sync-download/src/folder_guard.rs`, `adopt_marker(db, dir)`. Run it once before
  the first probe when `require_marker` is on, the folder exists and has no marker. It
  reads at most 20 newest completed `downloads` rows with `local_path` under `dir` and
  writes the marker if any of those files exists, logging info "Marked <dir> as the
  download folder: it holds files putio-sync downloaded". Tests in
  `putio-sync-download/tests/folder_guard.rs`:
  - A folder with a recorded file is adopted and downloads.
  - An empty folder is held with `Marker`.
  - A folder whose recorded files are all gone is held.
- [X] T026 [US1] Events: add `EventType::DownloadFolderUnavailable` and
  `EventType::DownloadFolderBack`, with payloads `{ path, reason }` and
  `{ path, held_secs }`, in `putio-sync-core/src/events.rs`, modelled on
  `LocalDiskLow` / `LocalDiskRecovered`. Update `putio-sync-core/src/events/schema.json`
  and `EVENTS.md`. The probe task emits them on `Began` and `Ended` only, with a `warn` /
  `info` log line. `Changed` only logs (FR-009). Test: three failed probes in a row emit
  exactly one event.
- [X] T027 [P] [US1] Metric: add the gauge `putio_sync_download_folder_held{reason}` in
  `putio-sync-telemetry/src/download.rs`, with labels exactly
  `missing|marker|unwritable|timeout`, 1 for the reason in force and 0 for the others. The
  probe task sets it on each transition. Test that the label set is closed.
- [X] T028 [P] [US1] Waiting reason: in `putio-sync-download/src/waiting.rs`, add
  `code::FOLDER_HOLD = "folder_hold"` and fields `reason`, `path`, and `setting =
  "download.require_folder_marker"` for `marker` only. `rule_hold` takes the path (change
  its call at `manager.rs:3699`). Add the case to `putio-sync-api/ui/waiting.js` and a case
  to `putio-sync-api/tests/ui/waiting.test.mjs`.
- [X] T029 [US1] Integration tests in `putio-sync-download/tests/folder_guard.rs`:
  - An empty folder with no marker holds: 0 claims and 0 deletes.
  - With `require_folder_marker = false` it downloads.
  - A hot reload of `require_folder_marker` from true to false resumes without a restart.
- [X] T030 [US3] Integration test in `putio-sync-download/tests/folder_guard.rs`: start
  held (missing), create the folder plus the marker, and the queued file downloads within
  5 s, using `tokio::time` with a real clock and a 5 s timeout (SC-002).
- [X] T031 [US1] Integration test in `putio-sync-download/tests/folder_guard.rs`: remove
  the folder while a slow mock download runs. The row ends up pending or retryable, not
  failed, and there are 0 deletes (FR-006).
- [X] T032 [US1] CHANGELOG.md, under Unreleased `### Added`: "Downloads wait when the
  download folder is missing, has no `.putio-sync-folder` marker, or can't be written to,
  and start again on their own when it is back."
- [X] T033 [US1] Run fmt, clippy `-D warnings` and `make ci`, commit PR 2, and run
  `cargo clean`. Then do the NAS check from quickstart.md "On the NAS" steps 1–4, with the
  rollback ready, before proposing the PRs.
  *NAS, 2026-12-02*: the download folder there is empty (Sonarr and Radarr move every
  file away), so adoption found nothing and the upgrade held for Marker, as R6 allows;
  creating the marker ended the hold at once. An empty stand-in folder held with nothing
  written. No queued file was tried (nothing new on Put.io). A stand-in owned by root
  stopped in setup mode ("not writable") before the guard ran.

**Checkpoint**: full protection; the queue page explains the hold.

---

## Phase 5: User Story 2: the owner sees why and what to do (P2), PR 3

**Goal**: Status, Doctor and the CLI name the folder, the reason and the fix.

**Independent test**: with the guard holding, `GET /api/system/status` shows
`download_folder.state == "held"`; the Doctor check is a Problem; `putio-sync status`
prints the line.

- [X] T034 Create branch `feat/073-download-folder-guard-3` stacked on PR 2.
- [X] T035 [US2] Test first, in `putio-sync-api/tests/` (a new `download_folder.rs`): the
  `GET /api/system/status` `download_folder` object exactly as in contracts/interfaces.md,
  with `state` `"available" | "held"`, and `reason` and `since` present only when held.
- [X] T036 [US2] In `putio-sync-api/src/routes/system/status.rs`, add `download_folder`
  from `DownloadManager`. Expose `folder_status()` in `putio-sync-download/src/manager.rs`,
  reading `gates.folder()` and `config.target_directory`.
- [X] T037 [US2] In `putio-sync-api/ui/pages/status.js` `headline()`, when
  `s.download_folder.state === "held"`, show tone `bad`, the text "Downloads held: the
  download folder is not available", the reason's fix (data-model.md table) and links to
  Doctor and **Check now**. It ranks below "Database unavailable" and above the rest
  (R10). Add a Node test `putio-sync-api/tests/ui/status_headline.test.mjs` covering the
  ranking. (Done in `putio-sync-api/tests/ui/download_folder.test.mjs`, next to the pure
  `ui/download_folder.js` that ranks it; `folder_status()` became `download_folder()` and
  `download_folder_path()`.)
- [X] T038 [P] [US2] In `putio-sync-doctor/src/checks/local.rs` `download_dir`, add the
  marker rule when `require_folder_marker` is on: a Problem "<path> has no
  .putio-sync-folder marker", with a fix that names the unmounted-share cause and
  `putio-sync folder confirm`. Extend the missing-folder fix text: "Mount the share or
  check the container's volume; putio-sync does not create it." Tests in the same file
  next to `download_dir_missing_is_a_problem` (line ~421).
- [X] T039 [P] [US2] In `putio-sync-cli/src/commands/status.rs`, add a "Download folder"
  line (`available`, or `held: <reason>` with the fix), and add `download_folder` to the
  JSON output (line ~65). All text goes through `t!`.

---

## Phase 6: User Story 3, Check now (P3), PR 3

- [X] T040 [US3] Test first, in `putio-sync-api/tests/download_folder.rs`:
  `POST /api/system/download-folder/check` answers 200 with the new state, and the hold
  ends at once after the folder is fixed. It needs sign-in.
- [X] T041 [US3] Implement the route in a new `putio-sync-api/src/routes/system/download_folder.rs`,
  registered in `putio-sync-api/src/routes/system/mod.rs`. It calls
  `DownloadManager::recheck_folder()`, which notifies the probe task and awaits one
  probe. Wire the **Check now** link from T037 to it, and add a button in the Doctor page's
  Download folder row.

---

## Phase 7: User Story 4: confirm a folder, turn the marker off (P3), PR 3

- [X] T042 [US4] (Moved into PR 2, so a fresh install's empty folder is marked by the
  wizard and not held with no way to confirm it until PR 3.) Test first, in `putio-sync-core/src/setup.rs` tests:
  `write_folder_marker(dir)`.
  - It writes `.putio-sync-folder` with the short text from data-model.md ("no secrets, ids
    or timestamps").
  - It refuses a missing `dir` and creates nothing.
  - It is idempotent.
- [X] T043 [US4] Implement `write_folder_marker` in `putio-sync-core/src/setup.rs` and call
  it where the wizard saves the folder: `check_folder` with `create` (line ~231),
  `putio-sync-cli/src/commands/setup.rs`, and `putio-sync-api/src/routes/setup.rs`. Use
  the same function in T025's adoption (replace any local writer).
- [X] T044 [US4] Test first, then implement `POST /api/system/download-folder/confirm` in
  `putio-sync-api/src/routes/system/download_folder.rs`. Answers: `200`; `404
  {"error":"folder_missing"}`; `409 {"error":"not_writable"}`; `400` for a non-absolute
  `path`. CSRF and sign-in follow other settings writes. It rechecks after writing.
- [X] T045 [P] [US4] Add the CLI command `putio-sync folder confirm [PATH]` in a new
  `putio-sync-cli/src/commands/folder.rs`, registered in `putio-sync-cli/src/cli.rs` and
  `commands/mod.rs`. It exits 1 with a message when the folder is missing or not writable,
  and never creates it. Add a test with a tempdir.
- [X] T046 [US4] In the Settings download-folder field (`putio-sync-api/ui/settings/`, in
  the file that saves `download.target_directory`): on save, when the new folder has no
  marker, ask "Use <path> as the download folder? putio-sync will put a small
  .putio-sync-folder file there." Yes calls confirm with `{path}` and then saves; No leaves
  the setting unchanged. Add the `download.require_folder_marker` switch to the settings
  catalog, and update `putio-sync-api/tests/ui/settings_catalog.test.mjs`.
- [X] T047 [US4] In the mock UI (`putio-sync-api/examples/mock_ui.rs`), seed a held state
  so the Status, Queue and Doctor views can be checked in the browser pane.

---

## Phase 8: Polish and cross-cutting (PR 3)

- [X] T048 [P] i18n: add every new UI string to `putio-sync-api/ui/i18n/en.json`, and fill
  the other 34 locale files through the `atranslate` skill. Add the CLI and Doctor `t!` and
  `msg!` strings to their catalogs (FR-014).
- [X] T049 [P] Docs:
  - a "Download folder guard" section in `site/book/src/configuration.md` covering what it
    protects against, the marker, how to move a download folder, and that watch folders
    are not covered;
  - the key in `site/book/src/config-reference.md`;
  - the Status line in `site/book/src/web-ui.md`;
  - a README note;
  - a 073 entry in `ROADMAP.md`.
- [X] T050 CHANGELOG.md, under Unreleased `### Added`: "Status, Doctor and `putio-sync
  status` say when downloads are held because of the download folder, with **Check now**
  and **Use this folder**, and `putio-sync folder confirm`."
- [X] T051 Check by hand in the browser pane, with the mock UI (quickstart.md "By hand"):
  the headline, the Queue reason, Doctor, Check now, and Settings confirm, in light and dark
  themes and at mobile width.
- [X] T052 Run fmt, clippy `-D warnings` and `make ci`, commit PR 3, and run `cargo clean`.
  Run `/speckit-converge` against this tasks.md before proposing PRs.

---

## Dependencies

- Phase 2 (T002–T007) blocks everything after it.
- **PR 1** (T008–T018) needs T003–T007. It is independent of PRs 2 and 3, and is the MVP.
- **PR 2** (T019–T033) needs PR 1: it uses `probe_with_timeout`, and the no-create rule
  closes the race between gate and claim.
- **PR 3** (T034–T052) needs PR 2 for `gates.folder()` and the probe task.
- Inside PR 3: US2 (T035–T039) first, then US3 Check now (T040–T041) and US4
  (T042–T047), then polish.

## Parallel examples

- **Phase 2**: T002, T003 and T005 together (core enum, core path util, download probe
  tests).
- **PR 1**: T014, T015 and T016 alongside T009–T013 (different files).
- **PR 2**: T020, T027 and T028 alongside T021–T023.
- **PR 3**: T038 and T039 alongside T036–T037; T045 alongside T044; T048 and T049 at the
  end.

## Implementation strategy

1. **MVP = PR 1.** It stops the data loss with no new UI or config. Ship it first.
2. PR 2 adds the hold and the marker. Test it on the NAS before proposing it.
3. PR 3 makes it visible and fixable. Each PR is green and shippable on its own.
