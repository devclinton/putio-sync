# Feature 069: Other cloud providers

**Roadmap**: 069 · **Status**: step 1 built (the provider interface); no second provider yet

## Problem

putio-sync works with Put.io only, and the Put.io client is called directly from most of
the workspace: the downloader, the API, the Radarr/Sonarr service, storage, the pre-check,
the doctor, DLNA, the watcher and the CLI. A second provider cannot be added until the
code that only needs "a cloud account with transfers and files" stops naming Put.io.

## What it does

The whole item: Real-Debrid, AllDebrid, Premiumize and TorBox work as well as Put.io, each
behind its own sign-in. What a provider cannot do is turned off for it, and said so.

Step 1, built here: a provider interface with Put.io as its only implementation. Nothing
a user can see changes.

## User stories

- **US1** (step 1) A Put.io user sees no difference: same config, API, CLI, UI and metrics.
- **US2** (step 1) A developer adds a provider by implementing one trait, and the sync,
  download and delete path runs on it without a change to the downloader.
- **US3** (later) A user signs in to another provider and their transfers download.
- **US4** (later) A feature the provider lacks is off, and the UI and CLI say why.

## Requirements

- **FR-001** `putio_sync_client::Provider` covers the operations every provider has: the
  account and its space, add a transfer (link or .torrent), list transfers, one transfer,
  cancel transfers, list a folder, one file, a download link, the request that fetches a
  link, delete files.
- **FR-002** The trait is object safe, and the app holds one `Arc<dyn Provider>`. Holding
  several later is a change to the app state, not to the trait.
- **FR-003** Ids cross the interface as `RemoteId`, not as a bare number. It wraps Put.io's
  `i64` today (see "Left open by step 1").
- **FR-004** `Capabilities` says what a provider does beyond FR-001. Put.io sets every
  flag. Step 1 gates nothing on a flag; the flags are read when a second provider exists.
- **FR-005** Put.io-only operations are reached through `Provider::as_putio()` or
  `require_putio()`, never by a cast. A provider that is not Put.io gets an error from
  `require_putio`; with only Put.io it cannot happen.
- **FR-006** No config key, route, CLI flag, metric, env var, UI string or DB column
  changes, and no crate or binary is renamed.
- **FR-007** A test drives sync, download and delete with a provider that is not Put.io.

## The escape hatch: what each later provider must face

Through `require_putio` / `as_putio` (13 call sites):

| Feature | Where | Put.io operation |
|---|---|---|
| Rename and move on Put.io (organise, and its undo) | `putio-sync-download/src/organise.rs` | `rename_file`, `move_files`, `create_folder` |
| Radarr/Sonarr category folders | `putio-sync-arr/src/service.rs` | `create_folder` |
| Search | `routes/putio/files.rs` | `search_files` |
| A folder by its path | `handlers/files.rs` | `resolve_path` |
| Retry, re-add, retry many, clear finished | `routes/putio/transfers.rs` | `retry_transfer`, `readd_transfer`, `clean_transfers` |
| Add a transfer from an uploaded file | `handlers/transfers.rs` | `add_transfer_file` (the upload endpoint) |
| Watch-folder scan from the API | `routes/local/watcher.rs` | the file manager's scan |
| Clear finished transfers before a pre-check | `putio-sync-precheck/src/putio.rs` | `clean_transfers` (skipped for others) |

Still holding the Put.io client by type (not moved in step 1):

| Feature | Crate |
|---|---|
| Sign-in (OAuth device flow), setup wizard, token check | `putio-sync-api` setup routes, `putio-sync-cli` login/setup |
| Every CLI command that builds its own client | `putio-sync-cli` |
| MP4 conversion when a file arrives | `putio-sync-download/src/arrived.rs` |
| DLNA: streaming and MP4 | `putio-sync-dlna` |
| Subtitle lookup | `putio-sync-subtitles` |
| Watch folder: add by link or upload, file details | `putio-sync-file-manager` |
| Doctor: account probe, retry and re-add fixes, the walk | `putio-sync-doctor` |
| Empty-folder cleanup, client health | `putio-sync-core` |
| The pipeline's Put.io step | `putio-sync-pipeline` |
| Building the client and handing it out | `putio-sync-daemon`, `AppState::new` |

## Left open by step 1

- **Ids are numbers in the database.** `RemoteId` wraps an `i64`, as the `file_id` and
  `transfer_id` columns do. Real-Debrid and Premiumize ids are strings. The interface does
  not need to change for that; `RemoteId` and the columns do.
- **Models are Put.io's.** `FileEntry`, `Transfer`, `AccountInfo` and
  `FilesListResponse` cross the interface as they are. A provider fills them in. Most
  fields are optional; a transfer's status is a string in Put.io's words, which the
  callers match on.
- **Folder 0 is the root**, and files live in a tree. A provider without folders has to
  present its transfers as one.
- **Queue rows store the download link** when a file is queued. A provider whose links
  expire or are locked to an IP needs the link fetched when the download starts.
- **Errors are matched by Put.io's words** in a few places (`"Resource not found."`).

## Left out, and why

- **A second provider.** One per PR, after the open decisions in the plan are made.
- **Gating by capability flag.** Nothing to gate with one provider that has them all.
- **Renames.** What the project, binary and config keys are called is the owner's call.
