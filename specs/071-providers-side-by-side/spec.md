# Feature 071: Real-Debrid as a full provider, and two providers in one install

**Roadmap**: 071 · **Status**: design approved by the owner on 2026-11-30 (D1 to D7 as
proposed); being built step by step on one branch.

## Problem

069 put a provider interface under putio-sync and added Real-Debrid as an experimental
second provider. It is a long way from Put.io:

- One install uses one provider (`[provider] name`, one `[auth] token`). A Put.io user
  cannot add a Real-Debrid account beside it.
- `putio-sync daemon`, the command a NAS runs, refuses Real-Debrid.
- Radarr and Sonarr adds are refused, because a category is a folder at the provider and
  Real-Debrid has none.
- `.torrent` files and watch folders, the setup wizard, `putio-sync setup`, sign-in with
  a code, retry, and the one-shot commands are Put.io's only.
- The web UI has no place to see or set the provider.

## What it does

Real-Debrid does everything Put.io does where Real-Debrid has a way to do it, and says
plainly where it has none. One install can be signed in to Put.io and Real-Debrid at the
same time: both are synced into one queue, and each new download goes to one of them.

A Put.io install sees no change at any step: same config, API, CLI, UI, metrics, events
and database.

Real-Debrid stays marked experimental until someone has run it with a real account
(see "Not tested").

## User stories

- **US1** I run `putio-sync daemon` with Real-Debrid as my provider.
- **US2** Radarr and Sonarr send releases to Real-Debrid, and import them from the
  category's folder on disk as they do with Put.io.
- **US3** I drop a `.torrent` in a watch folder, or upload one in the web UI, and it is
  added on Real-Debrid.
- **US4** I keep my Put.io setup and add a Real-Debrid account beside it. Files from both
  download through the same queue, workers, limits and history.
- **US5** I say where a new download goes: when I add it, per Radarr/Sonarr category, per
  watch folder, and a default for everything else.
- **US6** I see which provider each transfer, file and queue row belongs to, and can
  filter by it.
- **US7** I sign in to a provider in the setup wizard, in Settings, or with
  `putio-sync login`, with a pasted token or a code typed on the provider's website.
- **US8** Settings shows each provider: signed in or not, the account, what it can do,
  and which one is the default.
- **US9** The one-shot commands work with Real-Debrid, or say why not.
- **US10** A control Real-Debrid cannot honour is switched off and says why (as in 069).

## Requirements

### Several providers

- **FR-001** The providers in use are the default one (`[provider] name`, signed in from
  `[auth]`, exactly as today) and each `[providers.<name>]` section that has credentials
  and is not `enabled = false`. A config without `[providers.*]` means what it does today.
- **FR-002** A file, transfer or queue row belongs to the provider its id says: a number
  is Put.io's, a text id starts with its provider's prefix (`rd:`). No table gains a
  provider column and nothing is migrated.
- **FR-003** With one provider in use, the program holds that provider as it does today.
  With several, the same seat is taken by a set that sends each call to the id's owner,
  lists transfers and the top level of files from all of them, and adds a new transfer on
  the provider chosen for it (FR-005).
- **FR-004** One queue, one set of workers, one bandwidth limit and one history serve all
  providers. A provider that fails to sign in or answer does not stop the others: its
  part of a sync is skipped with a warning, and its rows wait.
- **FR-005** A new transfer goes to, in order: the provider named in the request (web UI
  choice, API `provider` field, CLI `--provider`); the provider set for its source (a
  Radarr/Sonarr category, a watch folder); the default provider. There is no automatic
  fallback to another provider when the first refuses (D2).
- **FR-006** A feature is gated by the provider the thing belongs to, not by the install:
  retry on a Real-Debrid transfer asks Real-Debrid's capabilities. Install-wide jobs
  that are Put.io's (DLNA, MP4 conversion, organise, empty-folder cleanup, Put.io
  subtitles, storage free-up) run when Put.io is in use, on Put.io's files only.
- **FR-007** `delete after download` applies to every provider unless a provider's
  section sets its own `delete_after_download` (D4).

### Real-Debrid gaps

- **FR-010** `putio-sync daemon` runs with any provider. Jobs a provider cannot do are
  not started, with one log line each (as 069 step 5).
- **FR-011** Radarr and Sonarr adds work on a provider without folders. The category is
  kept with the item (it already is) and decides the folder on disk
  (`target/<category>/<name>`); nothing is created at the provider. Put.io keeps its
  category folders.
- **FR-012** Adding a `.torrent` is its own capability (`torrent_file`), separate from
  uploading a file to the account. The API upload, the watch folders and the release
  search's add use it. Watch folders add through the provider interface.
- **FR-013** Sign-in for Real-Debrid: a pasted API token, or Real-Debrid's device
  sign-in (a code typed at real-debrid.com). Device sign-in stores a client id, client
  secret and refresh token, and renews the access token before it expires. Both are in
  the setup wizard, `putio-sync setup`, `putio-sync login --provider` and Settings.
- **FR-014** Retrying a failed Real-Debrid torrent adds it again from its hash and
  removes the failed one. Clearing finished transfers stays off for Real-Debrid: a
  finished torrent is where its files live.
- **FR-015** The one-shot commands (`list`, `download`, `delete`, `transfers`, `create`,
  `queue add`, `free-space`) go through the provider interface and take `--provider`
  when several are in use. `clean-empty` stays Put.io's.
- **FR-016** Search by name works on Real-Debrid by filtering its torrent and file
  names (one list call, no new request per file).
- **FR-017** Where a provider has no storage quota, the UI, `status` and `free-space`
  say "no quota" and show what it has instead (Real-Debrid: active torrents of the most
  allowed, and days of premium left), not 0 bytes.
- **FR-018** Torrents Real-Debrid held before putio-sync: `[providers.real-debrid]
  existing = "ignore" | "download"`, default `ignore` when added beside another provider
  and `download` (today's behaviour) when it is the only one (D3). Which
  torrents putio-sync added, and which of their files are done, is kept in the database,
  so a restart loses neither.

### API and web UI

- **FR-020** `GET /status` keeps `provider` (the default one, unchanged) and gains
  `providers` (each in use: name, label, capabilities, signed in, default).
- **FR-021** Rows that carry a provider id (transfers, files, queue, downloads, history,
  Active) gain `provider` in JSON only when more than one provider is in use, so a
  one-provider install's JSON does not change by a byte. List endpoints take
  `?provider=`.
- **FR-022** New routes use neutral names (`/providers`, `/providers/{name}/…`,
  `/setup/providers/{name}/…`). Existing `/putio/…` routes stay, serve every provider,
  and are not renamed.
- **FR-023** Settings has a **Providers** card: one row per provider this version knows
  (signed in or not, account, what is switched off for it), sign in and sign out, and
  the default provider. Adding or removing a provider needs a restart at first; the card
  says so.
- **FR-024** With several providers, the Transfers, Files, Active and Queue pages show a
  provider badge per row and a filter; the add dialogs have a provider choice. With one,
  the pages are as today.

## What Real-Debrid has no equivalent for

| Put.io feature | For Real-Debrid | Why |
|---|---|---|
| Folders (browse, make, remove, save into) | Off, said so | There is no tree; a torrent is the folder |
| Move and rename, organise at the provider | Off, said so | Nothing to move within. Local placement is by category (FR-011) and folder rules |
| Subtitle lookup at the provider | Off; other subtitle sources still run on the downloaded file | No such call |
| MP4 conversion | Off, said so | Only streaming transcodes exist |
| Search | Emulated (FR-016) | Cheap and local |
| Retry a transfer | Emulated (FR-014) | Add again is the documented way |
| Clear finished transfers | Off, said so | It would delete the files |
| Storage quota and free-up | "No quota", free-up skips it (FR-017) | No byte quota exists |
| Callback when a transfer is done | Not needed; polling, as today | No such call |
| Empty-folder cleanup | Off | No folders |

## Names, with a rename possible later

Nothing is renamed in this feature. New names in shared code do not say Put.io unless
they mean Put.io the provider:

- Config: `[providers.<name>]`, `provider = "…"` keys. `[provider]` and `[auth]` stay.
- Routes and JSON: `/providers…`, `provider`, `providers`.
- Types and functions: `Providers`, `owner`, `torrent_file`; no new `putio_*` or
  `*_putio` in the client, download, API, arr or CLI crates outside Put.io's own code.
- Left as they are, for the rename to deal with in one PR with aliases: crate and binary
  names, `PUTIO_SYNC_*` env vars, `putio_*` metrics, `/putio/…` routes, database columns
  (`putio_status`, `not_on_putio`, `origin = 'putio'`), log fields, paths.
- New env vars keep the `PUTIO_SYNC_` prefix: it is the app's prefix today and gets one
  alias at a rename.

## Not tested

There is no Real-Debrid account. Everything here is built from Real-Debrid's API
documentation and tested against a stand-in server. The docs page keeps its warning, and
the word "experimental" is dropped only after a run with a real account (the checklist
in `plan.md`).

## Left out, and why

- **AllDebrid, Premiumize, TorBox.** 069's T019. This feature makes room for them.
- **Sending one release to both providers, or falling back automatically.** Real-Debrid
  ties links to an address and limits accounts; a second try on another provider should
  be a choice (D2).
- **Moving a transfer from one provider to the other.** Add it again on the other.
- **Signing in to two accounts of the same provider.**
- **Changing providers without a restart.** After the rest works.
- **Renames.** See above.

## Decisions (the owner's)

All seven were approved as proposed on 2026-11-30.

- **D1 One provider per install is reversed.** Decided 2026-11-29 for 069; the request
  for this feature asks for both at once. Taken as reversed.
- **D2 Routing.** Proposed: FR-005, no automatic fallback.
- **D3 Existing Real-Debrid torrents.** Proposed: FR-018.
- **D4 Delete after download per provider.** Proposed: FR-007.
- **D5 Where Real-Debrid files land.** Proposed: the same download directory and rules
  as Put.io's. Two things with the same name from the two providers then share a folder;
  the existing-file setting decides, as it does today for a re-download.
- **D6 Order of the steps.** Proposed in `plan.md`: the daemon first, then Radarr/Sonarr,
  then two at once.
- **D7 The name.** `putio-sync` stays; nothing is renamed here.
