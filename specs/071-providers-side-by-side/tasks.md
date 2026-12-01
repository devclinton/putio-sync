# Tasks: Real-Debrid as a full provider, and two providers in one install (071)

The steps are built on one branch (`feat/071-providers-side-by-side`), a commit or a few
per step, and go up as few PRs after a run on the owner's NAS (the owner's choice,
2026-11-30). Each step ends with tests, `cargo clippy -D warnings`, a CHANGELOG line and
the docs page brought up to date.

## Design

- [x] T001 Survey of what is Put.io's only, and where one provider is assumed
- [x] T002 `spec.md`, `plan.md`, this list
- [x] T003 The owner's answers to D1 to D7 written into `spec.md`

## Step 1: the daemon runs with any provider

- [x] T010 `putio-sync-daemon` holds `Arc<dyn Provider>`; `get_putio()` for Put.io's jobs
- [x] T011 CLI `daemon`: the refusal goes; Put.io's jobs start only with Put.io; a new
  token on reload signs either provider in again
- [x] T012 Test: the daemon on the stand-in Real-Debrid server, magnet to disk, nothing
  sent to Put.io
- [x] T013 Docs and CHANGELOG

## Step 2: Radarr and Sonarr without provider folders

- [ ] T020 Add without a category folder where the provider has none
- [ ] T021 The category decides the local folder; kept across a restart
- [ ] T022 Duplicate add and removal on Real-Debrid
- [ ] T023 Tests against the stand-in; Put.io's *arr tests unchanged
- [ ] T024 Merge with `fix/arr-sync-race`

## Step 3: `.torrent` adds and watch folders

- [ ] T030 `torrent_file` capability and gates
- [ ] T031 The watcher on `&dyn Provider`
- [ ] T032 Tests; Put.io's upload request pinned

## Step 4: several providers

- [ ] T040 `[providers.<name>]` config, validation, masking
- [ ] T041 `Providers`, `id_prefix`, `owner`
- [ ] T042 Gates ask the owner; a test per gate with two providers
- [ ] T043 Partial walk when a provider fails to list
- [ ] T044 `two_providers.rs`; `GET /status` `providers`

## Step 5: choosing where a download goes

- [ ] T050 `provider` on add (API, CLI) and on lists
- [ ] T051 Per category and per watch folder
- [ ] T052 `provider` in row JSON with several in use; one-provider JSON pinned

## Step 6: sign-in

- [ ] T060 Real-Debrid device sign-in and token renewal
- [ ] T061 Setup routes, wizard, `setup`, `login --provider`

## Step 7: web UI

- [ ] T070 Settings › Providers
- [ ] T071 Badge, filter, add-dialog choice, per-row gating
- [ ] T072 Storage per provider, "no quota"

## Step 8: one-shot commands

- [ ] T080 `list`, `download`, `delete`, `transfers`, `create`, `queue add`, `free-space`

## Step 9: retry, search, existing torrents

- [ ] T090 Retry by adding again
- [ ] T091 Search by name
- [ ] T092 `existing`, and marks kept in the database

## Step 10: docs and the real-account checklist

- [ ] T100 Provider page, two-providers guide, README
- [ ] T101 The checklist, run by someone with an account
