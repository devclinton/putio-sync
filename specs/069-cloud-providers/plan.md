# Plan: Other cloud providers (069)

## Approach

One step per PR. Step 1 is built; the rest wait on the open decisions below.

### Step 1 (built): the interface, Put.io behind it

1. `putio-sync-client/src/provider.rs`: `Provider` (object-safe; `BoxFuture`, no new
   dependency), `Capabilities`, `RemoteId`, `NewTransfer`, `require_putio`.
   `impl Provider for PutioApiClient` hands each call to the method the callers used
   before, and `impl Provider for Arc<P>` lets an `Arc` be passed where `&dyn Provider`
   is wanted.
2. The walk (`walk_files`, `walk_tree`) becomes free functions over `&dyn Provider`; the
   client's methods call them.
3. Callers of the common operations hold `Arc<dyn Provider>` or take `&dyn Provider`:
   download manager, verify, dry run, stream, organiser, API state and handlers, arr
   service, storage, pre-check, the daemon's stall check.
4. Put.io-only calls in those callers go through `require_putio` / `as_putio`.
5. The places that build the client (`AppState::new`, the daemon, the CLI) still take and
   make a `PutioApiClient`.

### Later steps

2. **Provider-neutral ids and links.** `RemoteId` able to hold a string; the `file_id`
   and `transfer_id` columns with it (a migration); the download link fetched when a
   download starts rather than stored when it is queued. No second provider yet.
3. **Capability gating.** The features in the spec's hatch tables check a
   `Capabilities` flag, and the API, UI and CLI say "not on this provider". A test per
   flag. Still Put.io only, with a test provider.
4. **Choosing a provider**: config, sign-in, setup wizard, doctor. Shape depends on the
   decisions below.
5. **The first other provider** (see the decision), in its own crate or module, with its
   sign-in and a recorded-response test suite.
6. **One PR for each of the other three.**
7. **Names**, if the decision is to rename: after everything works, as its own PR.

## Open decisions (the owner's; step 1 forecloses none)

1. **One provider per install, or several at once?**
   - One: a `provider` setting, one sign-in, every page as it is. Ids stay unique.
   - Several: every file, transfer, queue row and download carries its provider; ids are
     unique only per provider; the UI needs a provider on each row and a filter; "delete
     after download", space checks and the Radarr/Sonarr service each need a provider
     chosen.
   - Step 1 leaves both open: the trait is object safe and the state holds one
     `Arc<dyn Provider>`, which becomes a map without a change to the trait.
2. **What the project, binary and config are called when it is not only Put.io.**
   - Keep `putio-sync` everywhere, with the other providers as a feature of it.
   - Keep the binary, crates and keys; change only what the UI and docs call it.
   - Rename, with the old binary name, config keys, env vars (`PUTIO_SYNC_*`), metrics
     (`putio_*`), routes (`/putio/...`), snap, Docker image and Homebrew formula kept as
     aliases for a time.
   - Step 1 renames nothing.
3. **Which provider first?**
   - Premiumize is nearest Put.io (folders, links on the item, a transfer for every kind
     of source), so it tests the interface least and ships soonest.
   - Real-Debrid has the most users and is the furthest (no tree, two-step links, file
     selection, string ids), so it tests the interface most.
   - TorBox and AllDebrid sit between.

## Files (step 1)

- `putio-sync-client/src/provider.rs` (new), `lib.rs`, `walk.rs`
- `putio-sync-download/src/manager.rs`, `verify.rs`, `dry_run.rs`, `stream.rs`,
  `organise.rs`
- `putio-sync-api/src/lib.rs`, `handlers/files.rs`, `handlers/transfers.rs`,
  `routes/putio/files.rs`, `routes/putio/transfers.rs`, `routes/local/downloads.rs`,
  `routes/local/subtitles.rs`, `routes/local/watcher.rs`, `routes/releases.rs`,
  `routes/system/library.rs`, `routes/system/profile.rs`, `routes/system/stats.rs`
- `putio-sync-arr/src/service.rs`, `putio-sync-storage/src/lib.rs`,
  `putio-sync-precheck/src/putio.rs`, `report.rs`, `putio-sync-daemon/src/daemon.rs`
- Tests: `provider.rs` unit tests, `putio-sync-download/tests/provider_seam.rs` (new).
  Changed for types only: an import in the test modules of
  `putio-sync-download/src/stream.rs` and `putio-sync-storage/src/tests.rs`.

## Risks

- **A behaviour change hidden in the plumbing.** Two calls that could not fail can now:
  `download_link` returns a `Result`. For Put.io it is always `Ok`, so no path changes;
  each caller treats an error as it treats the neighbouring call's error.
- **One more allocation per call** (a boxed future) on calls that each make an HTTP
  request.
- **The interface is shaped by Put.io** (a tree, numeric ids, Put.io's models). The
  research lists where the others do not fit; step 2 deals with ids and links before any
  provider is written.
- **Half-moved crates.** The doctor, DLNA, watcher and CLI still hold the Put.io client,
  so the escape-hatch list in the spec is the measure of what is left.
