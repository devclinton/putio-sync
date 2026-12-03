# Implementation Plan: Download folder guard

**Branch**: `feat/073-download-folder-guard` | **Date**: 2026-12-02 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `/specs/073-download-folder-guard/spec.md`

## Summary

Stop putio-sync from downloading into, and deleting Put.io copies because of, a download
folder that is not the real one (an unmounted share or a stand-in empty folder). The guard
is a fourth hold in the existing 064 gates. The queue stops claiming, running downloads
pause, and the waiting reason shows on Queue and Active. A background probe checks once a
second, with a timeout, that the folder exists, holds a `.putio-sync-folder` marker and is
writable. Every Put.io delete that depends on the local copy probes first. The download
folder itself is never created; only subfolders inside it are. The hold is shown on Status,
in Doctor, in `putio-sync status`, through events and in a metric, and it ends on its own.
Existing installs adopt the marker automatically when the folder holds earlier downloads.
See [research.md](research.md) R1–R13.

## Technical Context

**Language/Version**: Rust stable, edition 2021; vanilla JS web UI (`putio-sync-api/ui`)

**Primary Dependencies**: tokio (spawn_blocking and timeout), chrono, tracing, existing
telemetry and events. **No new dependencies.**

**Storage**: none new. One bounded read of the `downloads` table at start (R6) and one
marker file in the user's folder.

**Testing**: `cargo test` with mockito (Principle III), tempdirs for folder states, a fake
probe for gate unit tests, `make ci`. UI checked in the browser pane against the
`mock_ui` example.

**Target Platform**: Linux (Docker on the NAS), macOS, Windows. Only `std::fs` calls; no
platform mount APIs.

**Project Type**: Cargo workspace: daemon, CLI, HTTP API and web UI.

**Performance Goals**: ≤ 2 `stat` calls a second, plus one write test a minute (SC-005);
hold to resume ≤ 5 s (SC-002).

**Constraints**: the check must never block the limiter (R2). Hot reload must not drop
in-flight downloads. No data deleted by default.

**Scale/Scope**: one folder per daemon. About 10 crates touched, all in small edits.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-checked after Phase 1 design.*

| Principle | Status | How |
|-----------|--------|-----|
| I. Crate Boundaries | ✅ | Guard logic lives in `download` (gates, probe, deletes). `create_below`, the marker writer, `FolderReason` and the event types live in `core` (used by download, cli, api, doctor). `api` and `cli` only expose it. No upward dependency. |
| II. Local-First Verification | ✅ | `make ci` before done. Quickstart lists the commands. |
| III. Tests Without Put.io | ✅ | mockito integration test `download/tests/folder_guard.rs`, tempdirs, fake probe. Each scenario starts red. |
| IV. Download Integrity | ✅ (strengthened) | No Put.io delete without a passing probe (R5). The root is never created (R4). |
| V. Observable by Default | ✅ | warn and info on hold change, two events, a gauge with a closed label set, Doctor check. |
| VI. Secrets Stay Secret | ✅ | The marker and events carry only the path and reason. |
| VII. Simplicity | ✅ | Reuses 064 gates, the waiting reasons and the Doctor check. One new config knob, needed by FR-011. No new dependencies. |
| Constraints: config documented | ✅ | `require_folder_marker` goes in `config.example.toml` and `config-reference.md`. Defaults are safe. |

No violations; Complexity Tracking stays empty.

**Post-design re-check**: still passes. The design keeps the check out of the limiter's
lock (R2), and the only API additions are additive (contracts).

## Project Structure

### Documentation (this feature)

```text
specs/073-download-folder-guard/
├── spec.md
├── plan.md              # this file
├── research.md          # R1–R13
├── data-model.md
├── quickstart.md
├── contracts/interfaces.md
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks
```

### Source Code (files touched)

```text
putio-sync-core/src/
├── path_utils.rs          # create_below(root, dir)                         (R4)
├── setup.rs               # write_folder_marker; wizard writes it           (R7)
├── config.rs              # download.require_folder_marker                  (R8)
├── events.rs, events/schema.json  # DownloadFolderUnavailable / Back        (R9)
└── download_folder.rs     # FolderReason (shared closed set)                (new, small)

putio-sync-download/src/
├── gates.rs               # Hold::Folder, FolderState, set_folder, priority (R1)
├── folder_guard.rs        # probe(), probe task with timeout, adoption      (new; R2, R3, R6)
├── manager.rs             # start probe task; create_below; delete probes; free_bytes_of (R4, R5, R11)
├── stream.rs              # create_below for the temp file's parent         (R4)
└── waiting.rs             # code::FOLDER_HOLD in rule_hold                  (R10)
putio-sync-download/tests/folder_guard.rs                                     (new)

putio-sync-telemetry/src/download.rs   # download_folder_held gauge          (R9)
putio-sync-storage/                    # test only: free-up with a missing folder (R5)
putio-sync-doctor/src/checks/local.rs  # marker rule + fix text              (R10)
putio-sync-api/src/routes/system/      # status field; check + confirm routes (R10, R7)
putio-sync-api/ui/                     # status.js headline, waiting.js, settings confirm, i18n/*.json
putio-sync-cli/src/commands/           # folder confirm; status line; download --delete probe (R5, R12)
config.example.toml, site/book/src/{configuration,config-reference,web-ui}.md, CHANGELOG.md
```

**Structure Decision**: existing workspace crates only. Two new small modules:
`download/src/folder_guard.rs` and `core/src/download_folder.rs`.

## Delivery

The constitution says one feature per branch. The prompt says one change per PR. Proposed
PR split, each green on its own:

1. **Never create the download folder, and probe before deletes** (R4, R5, R11, core
   probe). This alone stops the data loss.
2. **Hold the queue** (gates, probe task, marker, adoption, config, waiting reason, events,
   metric).
3. **Show and fix it** (Status, Doctor, CLI `status` and `folder confirm`, API routes,
   Settings confirm, i18n, docs).

The tasks step orders the work to match. The NAS check (quickstart) runs on the image built
from PR 2 or later.

## Complexity Tracking

None.
