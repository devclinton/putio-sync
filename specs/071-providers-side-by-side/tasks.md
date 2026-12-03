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

- [x] T020 Add without a category folder where the provider has none
- [x] T021 The category decides the local folder; kept across a restart
- [x] T022 Duplicate add and removal on Real-Debrid
- [x] T023 Tests against the stand-in; Put.io's *arr tests unchanged
- [x] T024 Merge with `fix/arr-sync-race`

## Step 3: `.torrent` adds and watch folders

- [x] T030 `torrent_file` capability and gates
- [x] T031 The watcher on `&dyn Provider`
- [x] T032 Tests; Put.io's upload request pinned

## Step 4: several providers

- [x] T040 `[providers.<name>]` config, validation, masking
- [x] T041 `Providers`, `id_prefix`, `owner`
- [x] T042 Gates ask the owner; a test per gate with two providers
- [x] T043 Partial walk when a provider fails to list
- [x] T044 `two_providers.rs`; `GET /status` `providers`

## Step 5: choosing where a download goes

- [x] T050 `provider` on add (API) and on the transfer list (CLI: with step 8; other lists: with step 7)
- [x] T051 Per category and for the watch folders (`[watch] provider`: one provider for all watch folders, not one per folder)
- [x] T052 `provider` in transfer rows with several in use; one-provider JSON pinned (file and queue rows: with step 7)

## Step 6: sign-in

- [x] T060 Real-Debrid device sign-in and token renewal
- [x] T061a `login --provider real-debrid` saves the token beside the default provider
- [x] T061 Wizard link routes (Real-Debrid on `/setup/putio/link`), `login --device`, `login --provider putio` beside another default. Left out: `putio-sync setup` in the terminal stays Put.io-only; the wizard sets up one provider

## Step 7: web UI

- [x] T070 Settings › Providers: `GET/PUT /providers`, `PUT /providers/:name/token` (checked with the provider, written key by key with `Config::edit_sign_ins`), `DELETE /providers/:name`, the card. Left out: signing in with a code from the card
- [x] T071 Badge, filter, add-dialog choice, per-row gating (`provider` on Files, Queue and Active rows only with several providers)
- [x] T072 Storage per provider, "no quota": `Provider::usage`, `GET /providers/:name/usage`, shown on the card. The Put.io page's storage card stays the default provider's

## Step 8: one-shot commands

- [x] T080 `list`, `download`, `delete`, `transfers`, `create`, `queue add`, `free-space`

## Step 9: retry, search, existing torrents

- [x] T090 Retry by adding again
- [x] T091 Search by name
- [x] T092 `existing`, and marks kept in the database

## Step 10: docs and the real-account checklist

- [x] T100 Provider page, two-providers guide, README
- [ ] T101 The checklist, run by someone with an account
  ([real-account-checklist.md](real-account-checklist.md) written; not run yet)
