# Implementation Plan: Stalled-transfer policy

**Branch**: `feat/074-stalled-transfer-policy` | **Date**: 2026-12-10 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/074-stalled-transfer-policy/spec.md`

## Summary

Stall detection (007) stays as it is. The feature adds four things:

- A **persisted stall record**, a new `transfer_stalls` table that seeds the in-memory
  `StallTracker` at start.
- A **pure decision function**, `stall::decide`, shared by the daemon and the Settings
  preview.
- **Actions** in the existing stall loop:
  - Hand back to the arr, through a `StalledOwner` trait that `ArrService` implements.
  - Re-add, through a new `Provider::readd` and `Feature::Readd`.
  - Cancel, through the existing `cancel_transfers`.
  - Notify.
- **Reporting**: `StallInfo` fields, a Keep waiting endpoint and CLI command, the Doctor
  wording, a `transfer.given_up` event and a `putio_sync_transfers_given_up_total`
  counter.

Several spec items already exist on main and need no work. Log-once and the stale-list
skip are done, and the Doctor already lists each stalled transfer. See
[research.md](research.md).

## Technical Context

**Language/Version**: Rust stable (`rust-toolchain.toml`), edition 2021

**Primary Dependencies**: The existing ones: tokio, sqlx (SQLite), reqwest, axum, tracing
and prometheus. **No new crates.**

**Storage**: SQLite gets one new table, `transfer_stalls` ([data-model.md](data-model.md)).

**Testing**: `cargo test`, with wiremock stand-ins for Put.io and Real-Debrid, the stand-in
provider from 069, and the arr test servers. No network is needed.

**Target Platform**: The Linux daemon (the Docker image on Unraid), plus the desktop CLI.

**Project Type**: A Cargo workspace with a daemon, an HTTP API with a vanilla-JS UI, and a
CLI.

**Performance Goals**: The stall loop stays under 1 s of work per check for 100 transfers.
It writes to the database only when something changes, not on every observe.

**Constraints**:

- Nothing on the local disk is touched (FR-008).
- At most one action per transfer per check (FR-011).
- Actions run one after another.

**Scale/Scope**: Tens of transfers on a home install. Seven crates change: core, client,
db, arr, daemon, api (including the UI) and cli. The notify and telemetry crates each get a
small addition.

## Constitution Check

| Principle | Check | Status |
|---|---|---|
| I. Crate boundaries | Decision logic and types go in `core`, the table in `db`, re-add in `client` and hand-back in `arr`. The `StalledOwner` trait seam avoids a new daemon→arr dependency. No upward dependencies. | Pass |
| II. Local-first verification | `make ci` is the gate. The quickstart lists the per-crate test runs. | Pass |
| III. Tests without Put.io | Every action is tested against wiremock, stand-in providers and the arr test server. The NAS check is extra, not required. | Pass |
| IV. Download integrity | The policy never deletes local files and never deletes Put.io *files*, only unfinished transfers. A test snapshots the temp dir around each action. `--dry-run` maps to the preview endpoint. CLI `keep-waiting` is not destructive. | Pass |
| V. Observable by default | Structured WARN lines for each action, a bounded-label counter, the event, and Doctor details. | Pass |
| VI. Secrets | No tokens in the new events or logs. Magnets are already logged by 007's re-add error, with no token in them. | Pass |
| VII. Simplicity | Three config keys plus one per arr category. One table. No new dependency. Per-folder or per-rule actions are deferred. | Pass |

Rechecked after design: no violations, so Complexity Tracking is empty.

## Project Structure

### Documentation (this feature)

```text
specs/074-stalled-transfer-policy/
├── spec.md
├── plan.md              # this file
├── research.md          # R1–R10 decisions
├── data-model.md        # table, core types, config, event, metric
├── quickstart.md        # automated scenarios and the NAS check
├── contracts/
│   └── interfaces.md    # API, config, event, metric, CLI, logs, trait seam
├── checklists/
│   └── requirements.md
└── tasks.md             # next: /speckit-tasks
```

### Source Code (files touched)

```text
putio-sync-core/src/stall.rs          # StallPolicy, Decision, decide(), StalledOwner,
                                      #   tracker restore/drain_changes/keep_waiting
putio-sync-core/src/config.rs         # TransfersConfig +3 keys, ArrCategory.stalled, validation
putio-sync-core/src/events.rs         # transfer.given_up
putio-sync-client/src/provider.rs     # Feature::Readd, Provider::readd
putio-sync-client/src/transfers.rs    # Put.io readd via readd_transfer
putio-sync-client/src/realdebrid.rs   # shared re-add helper; readd without the "failed" check
putio-sync-client/src/providers.rs    # route readd by owner
putio-sync-db/src/schema.rs, stalls.rs (new), lib.rs   # transfer_stalls
putio-sync-arr/src/service.rs         # impl StalledOwner (owner, give_up)
putio-sync-daemon/src/daemon.rs       # restore at start; decide + act after observe; persist
putio-sync-telemetry/src/transfers.rs # given_up counter
putio-sync-notify/src/message.rs      # transfer.given_up text
putio-sync-doctor/src/checks/putio.rs # planned action in details; failing ids in run log
putio-sync-api/src/models/transfers.rs, routes/putio/transfers.rs,
  routes/system/status.rs, routes/system/settings.rs   # StallInfo fields, keep-waiting, preview
putio-sync-api/ui/pages/{transfers,active,status}.js, settings card, i18n/*.json
putio-sync-cli/src/commands/transfers.rs, daemon.rs (wire StalledOwner)
config.example.toml, EVENTS.md, CHANGELOG.md, site/book guide page
```

**Structure decision**: these are the existing workspace crates. No new crate is added.

## Delivery: three PRs, in order

The project's habit is one change per PR, and each of these stands on its own:

1. **Persisted stall record** (User Story 2):
   - The table, the tracker's restore and drain, and the daemon wiring.
   - No behaviour change apart from ages surviving a restart, and no second "Transfer
     stalled" line after a restart.
2. **Policy and actions** (User Stories 1, 3 and 5):
   - The config keys, `decide`, `Provider::readd` and the `StalledOwner` impl.
   - The actions in the stall loop, the event, the metric and the notify text.
   - It is off for non-arr transfers by default (notify). Arr grabs are handed back after 7
     days.
3. **Saying why** (User Stories 4 and 6):
   - The `StallInfo` fields, Keep waiting in the API, CLI and UI, the Settings preview, the
     Doctor wording, Status, i18n and the docs page.

Each PR adds its own CHANGELOG line and keeps `make ci` green.

## Risks

- **Arr hand-back acting on a slow but healthy torrent.** The 7-day default, Keep waiting,
  the per-category `notify` setting and the preview all limit this.
- **Re-add on Real-Debrid has not been tested with a real account** (as for 071). It is
  labelled experimental in Settings.
- **The first deploy starts every clock at zero.** Existing old stalls take the threshold
  plus the give-up time again before anything happens. This is documented in the
  quickstart and the changelog.

## Complexity Tracking

None.
