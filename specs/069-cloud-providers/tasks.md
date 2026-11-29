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

- [ ] T014 Decisions: one provider or several, names (which provider first: Real-Debrid)
- [x] T015 The link asked for when a download starts and on a retry, and not at queue
  time where links expire (step 2)
- [x] T021 `research.md`: the Real-Debrid column checked against its API documentation
- [x] T022 Design for provider-neutral ids, with the SQLite facts it rests on pinned by
  `remote_id_storage.rs` (plan.md, "Ids")
- [ ] T023 Tests pinning today's JSON for ids (API, events) before the type moves
- [ ] T024 `RemoteId` as number-or-text, in the trait's models, with JSON and SQLite forms
- [ ] T025 Rebuild the eight tables keyed on the row id; migration test from the previous
  schema with rows in every table
- [ ] T026 Database repositories, then download, API, *arr, doctor, pipeline on `RemoteId`
- [ ] T016 Capability gating, with what is off said in the API, UI and CLI
- [ ] T017 Choosing a provider: config, sign-in, setup, doctor
- [ ] T018 The first other provider
- [ ] T019 The other three, one PR each
- [ ] T020 The remaining crates off the Put.io client: doctor, DLNA, subtitles, watcher,
  core, pipeline, CLI
