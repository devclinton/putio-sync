# Tasks: Other cloud providers (069)

## Phase 1: Survey and spec (step 1)

- [x] T001 Map every direct use of the Put.io client in the workspace
- [x] T002 `research.md`: capability matrix for Put.io, Real-Debrid, AllDebrid,
  Premiumize and TorBox, with what is unconfirmed marked
- [x] T003 `spec.md`, `plan.md`: the later steps and the open decisions

## Phase 2: The interface (step 1)

- [x] T004 `provider.rs`: `Provider`, `Capabilities`, `RemoteId`, `NewTransfer`,
  `require_putio`; Put.io as the implementation
- [x] T005 The walk over `&dyn Provider`
- [x] T006 Download manager, verify, dry run, stream and organiser on the interface
- [x] T007 API state, handlers and routes on the interface
- [x] T008 Arr service, storage, pre-check and the daemon's stall check on the interface
- [x] T009 Put.io-only calls in the moved code go through `require_putio` / `as_putio`

## Phase 3: Tests and docs (step 1)

- [x] T010 Unit tests: capabilities, the hatch, `RemoteId`, the same calls as the client
- [x] T011 `provider_seam.rs`: a provider that is not Put.io is synced, downloaded and
  deleted from
- [x] T012 CHANGELOG, ROADMAP
- [x] T013 All checks pass; no string, config or catalog change

## Later steps (see plan.md)

- [ ] T014 Decisions. Decided 2026-11-29: Real-Debrid first; one provider per install.
  Still open: what the project is called when it is not only Put.io (`putio-sync`
  stays for now, nothing is renamed)
- [x] T015 The link asked for when a download starts and on a retry, and not at queue
  time where links expire (step 2)
- [x] T021 `research.md`: the Real-Debrid column checked against its API documentation
- [x] T022 Design for provider-neutral ids, with the SQLite facts it rests on pinned by
  `remote_id_storage.rs` (plan.md, "Ids")
- [x] T023 Tests pinning today's JSON for ids before the type moves:
  `putio-sync-api/tests/id_json.rs` (queue, history, transfers, a transfer's files,
  files, a path parameter) and one CLI test in `putio-sync-cli/tests/doctor.rs`. Events
  are pinned by `events_doc.rs` against `schema.json`; the Radarr/Sonarr and qBittorrent
  endpoints carry their own ids and hashes, not the provider's, and are pinned by
  `arr_rpc.rs` and `qbit_api.rs`
- [x] T024 `RemoteId` as number-or-text with its JSON and SQLite forms; the trait's
  methods take it and Put.io answers "not a Put.io id" for a text one. The trait's
  models (`FileEntry`, `Transfer`) held numbers until T026
- [x] T025 The eight tables keyed on the row id rebuilt (`Database::migrate_id_keys`);
  `putio-sync-db/tests/id_key_migration.rs` from the previous schema
- [x] T026 Models and repositories on `RemoteId`: the trait's models, then
  `putio-sync-db`, then download, API, *arr, doctor, pipeline, CLI. What stays on
  numbers behind a Put.io edge is listed in plan.md ("Ids, the models and
  repositories"). Pins: `id_text.rs`, `id_log.rs`, the hook file test in `locate.rs`
- [x] T016 Capability gating, with what is off said in the API, UI and CLI (step 5):
  `Feature`, `require` and `putio_for` in `putio-sync-client/src/provider.rs`; the API
  answers 501, a command says it is not available, the doctor skips the check, the
  daemon does not start the job and says so once, the UI switches the control off.
  `GET /status` has `provider` (name, label, capabilities). Tests:
  `putio-sync-api/tests/provider_gates.rs`, `putio-sync-api/tests/ui/provider.test.mjs`
- [x] T017 Choosing a provider: config, sign-in, setup, doctor (step 5): `[provider]
  name`, default `putio`, read at startup; an unknown name is a config error. The one
  place a provider is registered is `putio-sync-client/src/registry.rs`. Put.io is the
  only name accepted
- [x] T027 A stand-in provider for tests (`putio_sync_client::testing::FakeProvider`:
  text ids, no folders, links that run out), not in the registry. A text id goes from
  the queue to a finished download in `putio-sync-download/tests/text_ids.rs`
- [x] T018 The first other provider: Real-Debrid (step 6), experimental and not run
  against a real account. `putio-sync-client/src/realdebrid.rs` behind the registry;
  sign-in is a pasted API token (`putio-sync login`, and the setup API); it runs under
  `putio-sync server --download`. A link the download host answers 410 or 404 for is
  asked for again once, for providers whose links expire. Tests against a mock:
  `putio-sync-client/src/realdebrid/tests.rs`, `putio-sync-download/tests/real_debrid.rs`,
  `putio-sync-api/tests/setup_real_debrid.rs`. Left for later: Real-Debrid's device
  sign-in; the daemon and the browser wizard for it (with T020); `.torrent` upload
  through the API (the provider takes one, the API gate is Put.io's); Radarr/Sonarr
  categories without folders; which files of a torrent were deleted, kept across a
  restart
- [ ] T019 The other three, one PR each
- [ ] T020 The remaining crates off the Put.io client: doctor, DLNA, subtitles, watcher,
  core, pipeline, CLI
