# Plan: Real-Debrid as a full provider, and two providers in one install (071)

## Approach

One step at a time on one branch, with few PRs at the end (the owner's choice; 069 was
one PR per step). Each step leaves a Put.io install as it was, and says how that is
checked. The first three steps make Real-Debrid usable on its own on a NAS (daemon,
Radarr/Sonarr, `.torrent`); the next four put two providers in one install; the rest
close the remaining gaps.

## Approaches considered for two providers

1. **A set in the provider's seat (chosen).** `Providers` holds the providers in use and
   itself implements `Provider`: a call with an id goes to the id's owner, lists are
   joined, a new transfer goes to the chosen provider. The download manager, storage,
   the arr service, the doctor and the API keep holding one `Arc<dyn Provider>`. With
   one provider in use the set is not built: the provider is handed out as today, which
   is what makes "no change for Put.io" checkable. Cost: `capabilities()` on the set
   means nothing, so every gate must ask the owner (`Providers::owner(&id)`); the gates
   are listed in 069's plan and each has a test.
2. **Every component takes the list.** The manager, storage, arr and API each loop over
   providers. Clear, and about 30 call sites in the download crate alone change at once
   (`manager.rs` 17, `organise.rs` 6, `verify.rs` 3, `arrived.rs` 2), with the sync
   loop's "what is gone" logic rewritten per provider. More risk to Put.io for the same
   result.
3. **A download manager per provider.** Two queues, two worker pools, two bandwidth
   limits to keep in step, and every API route choosing a manager. Rejected.

## What exists that this rests on (checked on `origin/main` at 04b32354)

- Ids say their provider: a number is Put.io's, `rd:…` is Real-Debrid's. No table has a
  provider column, and none is needed (`RemoteId::provider_id()`).
- The sync walks `list_files(0)` and `list_transfers()`; it removes nothing in bulk for
  being absent from a listing, except streamed files and file choices on a full walk
  (`manager.rs` around 2924 and 2974). With a set, a provider that failed to list must
  mark the walk as not full, so its choices and streamed files are not forgotten.
- The daemon crate holds `Option<Arc<PutioApiClient>>` and `get_client()` hands the
  concrete client to cleanup, storage, `Mp4Step`, `Organiser`, the pipeline, the doctor,
  DLNA, `AppState::new` and the watch folders. Storage, the doctor and `AppState` already
  take `Arc<dyn Provider>`.
- `server --download` on Real-Debrid already runs the workers and the sync loop on the
  API's download manager. `server` on Put.io keeps its own transfer watcher thread.
- `arr_items.category` is stored per item. The category folder at Put.io is also what
  puts the files under `target/<category>` on disk, because a file's local path is its
  path at the provider. The download manager has a `redirect` hook that replaces a
  file's local folder; the arr service can use it for a provider without folders.
- The watcher (`putio-sync-file-manager/src/watcher.rs`) takes `&PutioApiClient` and
  calls `add_transfer_url`, `add_transfer_file`, `get_file_details`, `list_transfers`.
- Real-Debrid's provider already takes a `.torrent` in `add_transfer`; the API gate in
  front of it is `Feature::Upload`.
- Settings cards are a view struct and GET/PUT route in `routes/system/settings.rs`, a
  `GroupInfo`, and a `GROUPS` row and `SECTIONS` id in `ui/settings/`.

## Steps

### Step 1: the daemon runs with any provider (US1, FR-010)

- `putio-sync-daemon`: `client: Option<Arc<dyn Provider>>`, made by
  `putio_sync_core::provider::connect`. `get_client()` returns the provider;
  `get_putio()` returns `Option<Arc<PutioApiClient>>` for the jobs that are Put.io's.
- `run_watch_loop`, `run_stall_loop`: the stall loop on the interface; the watch loop
  stays Put.io's until step 3 and is not started otherwise.
- CLI `daemon.rs`: `daemon_is_putio_only` goes. `Mp4Step`, `Organiser`,
  `pipeline.use_putio`, `MediaServer::new`, `PutioWatch.attach` are built only when
  `get_putio()` is `Some`; `jobs_off` already names each as off. `apply_token` on reload
  becomes "sign the provider in again with the new token" for either provider.
- Setup mode under `daemon` for Real-Debrid: the existing token route; the wizard pages
  are step 6.
- **Put.io check:** `get_putio()` is `Some` and every job gets the client it got. The
  existing daemon tests pass unchanged; a new test starts the daemon on the stand-in
  Real-Debrid server, adds a magnet and sees the file downloaded, and asserts no request
  reached Put.io's host.
- Docs: `real-debrid.md` (daemon works), CHANGELOG.

### Step 2: Radarr and Sonarr without provider folders (US2, FR-011)

- `ArrService::send`: where the provider lacks `save_into_folder`, add with no parent
  and skip `cached_category_folder`.
- Placement: when an item's files are queued (`move_to_local`), a provider without
  folders gets the local folder `<category>/<root name>` through
  `DownloadManager::enqueue_tree_under`, which stores it in the queue rows so a restart
  keeps it. (As built: not the redirect hook, which the pipeline already holds. The
  folder sync leaves an item's files alone until then, by the race fix merged here.) `output_path` reports the same
  `target/<category>/<name>` as today.
- Real-Debrid specifics: "already active" (error 33) on an add of a hash the account
  holds is answered as a duplicate with the existing torrent; removal by the *arr deletes
  the torrent.
- Merge with `fix/arr-sync-race` (c6ae4362) here: it changes the same functions in
  `service.rs`, `manager.rs` and `db/arr.rs`. Land that branch first or rebase on it.
- **Put.io check:** `arr_rpc.rs` and `qbit_api.rs` unchanged and passing; a Put.io add
  still creates and uses its category folder.

### Step 3: `.torrent` adds and watch folders on the interface (US3, FR-012)

- `Capabilities::torrent_file` and `Feature::TorrentFile`; Put.io and Real-Debrid have
  it. `handlers/transfers.rs`, `routes/search.rs` and the watcher scan route gate on it;
  `Feature::Upload` keeps meaning "a file into the account".
- The watcher takes `&dyn Provider` (`add_transfer` with a link or the file's bytes,
  `file`, `list_transfers`); `parent_folder_id` applies where `save_into_folder` is true.
- The daemon and `server --watch` start the watcher for any provider with
  `torrent_file`.
- **Put.io check:** the watcher's tests unchanged; the request Put.io receives for an
  upload is compared with a recorded one.

### Step 4: several providers in the config, and the set (US4, FR-001 to FR-004, FR-006)

- Config: `[providers.<name>]` with `enabled`, `token` and (step 6) the device sign-in
  fields; secrets masked and never written by a settings save, as `[auth]`. Validation:
  unknown name, a section for the default provider that disagrees with `[auth]`.
  `provider.providers` joins `RESTART_ONLY`.
- `putio-sync-client/src/providers.rs`: `Providers` (FR-003), `owner(&RemoteId)`,
  `get(name)`, `default()`. `ProviderInfo` gains `id_prefix`. `list_files(0)` joins the
  roots; a provider that fails is skipped and reported, and the walk is marked partial.
- `core::provider::connect` returns the single provider or the set.
- Gates: `require` and `putio_for` take the owner. Each gate in 069's table gets a test
  with two providers: allowed on a Put.io id, refused on an `rd:` id.
- Install-wide Put.io jobs take `providers.get("putio")` and skip ids that are not
  numbers (they already do, at the edges 069 step 4 lists).
- A new transfer goes to the default provider; choosing is step 5.
- `GET /status` gains `providers`.
- **Put.io check:** with no `[providers.*]` the set is never built; `id_json.rs` and the
  config round-trip tests are unchanged. New: `two_providers.rs` in the download crate
  (Put.io mock and Real-Debrid mock, one queue, both downloaded, one failing provider
  does not stop the other).

### Step 5: choosing where a download goes (US5, US6 in the API; FR-005, FR-021)

- `NewTransfer.provider: Option<&str>`; API `provider` on the add routes and
  `?provider=` on the lists; CLI `--provider`.
- `[arr.categories.<name>] provider = "…"` and a `provider` on each watch folder
  (the watch config becomes a list of folders with the old keys read as one folder).
- `provider` in row JSON when several are in use.

As built: the provider is chosen before the call (`choose`, `named`, `member` in the
client) instead of carried in `NewTransfer`, the watch folders share one `[watch]
provider` (the watch config stays one table), and `--provider` on the CLI waits for
step 8, where the one-shot commands move to the interface.

### Step 6: sign-in (US7, FR-013)

- Real-Debrid device sign-in in the client (`/oauth/v2/device/code`,
  `/device/credentials`, `/token`), with renewal before expiry and the renewed token
  saved.
- `/setup/providers/{name}/link` (start, check) and `/token`; `/setup/putio/*` kept as
  they are. The wizard's first account step asks which provider; `putio-sync setup` and
  `putio-sync login --provider` the same.

### Step 7: the web UI (US6, US8, US10; FR-023, FR-024)

- Settings › Providers card; sign in and out from it; the default provider.
- Provider badge and filter on Transfers, Files, Active, Queue; provider choice in the
  add dialogs; per-row gating from the row's provider.
- Storage tiles per provider, with "no quota" (FR-017).

### Step 8: one-shot commands (US9, FR-015)

- `list`, `download`, `delete`, `transfers`, `create`, `queue add`, `free-space` on the
  interface with `--provider`.

### Step 9: retry, search and existing torrents (FR-014, FR-016, FR-018)

- Retry by adding again; search by filtering names; `existing`; "added by putio-sync"
  and per-file done marks in the database (`transfer_origins` and a small new table).

### Step 10: docs, and the real-account checklist

- `real-debrid.md` rewritten as a provider page; a "two providers" guide; README.
- The checklist a person with an account runs before "experimental" is dropped: sign in
  both ways; magnet and `.torrent`; a multi-file torrent (link order); a link that
  expires mid-download; delete after download; a Radarr grab and import; the rate limit
  under a 200-torrent account; an address change.

## Risks

- **Built blind.** No real account. Each assumption 069 step 6 lists still stands, and
  device sign-in adds more (token lifetimes, what a revoked client answers).
- **The set hides a wrong gate.** A gate that asks the set, not the owner, would allow
  or refuse wrongly. Mitigation: the set's `capabilities()` is empty (everything
  refused), so a missed gate fails closed, and step 4's per-gate tests.
- **Two listings, one walk.** A provider that is down must not look like "its files are
  gone". Covered by the partial-walk mark and a test.
- **Same names from two providers** land in one folder (D5).
- **Real-Debrid's account rules.** One address per account; a NAS behind a VPN that
  changes address can put the account at risk. Said in the docs, not solvable here.
- **`delete after download` on a Real-Debrid library.** With `existing = "download"` it
  would empty an account's old torrents. Hence the default in FR-018.
