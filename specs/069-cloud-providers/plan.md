# Plan: Other cloud providers (069)

## Approach

One step per PR. Step 1 is built, and the links half of step 2. The ids half of step 2 is
designed below and not built. The owner chose Real-Debrid as the first other provider;
the other two decisions are still open.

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

2. **Provider-neutral ids and links.** In two parts; see "Step 2" below.
3. **Capability gating.** The features in the spec's hatch tables check a
   `Capabilities` flag, and the API, UI and CLI say "not on this provider". A test per
   flag. Still Put.io only, with a test provider.
4. **Choosing a provider**: config, sign-in, setup wizard, doctor. Shape depends on the
   decisions below.
5. **The first other provider** (see the decision), in its own crate or module, with its
   sign-in and a recorded-response test suite.
6. **One PR for each of the other three.**
7. **Names**, if the decision is to rename: after everything works, as its own PR.

## Step 2

### Links (built)

What was there: a queue row stores a `download_url`, written when the file is queued.
Nothing has downloaded from it for some time: `run_claimed` already made the link again
when a download started, on `main` as after step 1. So rows queued before any upgrade
work, whatever their stored link says, and a paused or failed row that is resumed gets a
link when it starts. Two things were still wrong for a provider whose links cost a call
and expire:

1. **A link was asked for per file at queue time** (the sync, the verify requeue, the
   Library check's requeue). On Real-Debrid that is one `unrestrict/link` call per file
   against 250 requests a minute, for a link nobody downloads from.
2. **A retry inside one download used the link the download started with**, so a link
   that ran out mid-file would be tried again until the retries were used up.

What changed:

- `Capabilities::lasting_links`: a link stays good for as long as the file does and
  costs no call. True for Put.io, whose link is an address on its API.
- `link_to_keep(provider, id)`: the link for a queue row. The provider's where links
  last, an empty string where they do not. The three queue-time callers use it. Put.io
  rows are written exactly as before, so an earlier binary reads the same rows.
- `DownloadManager::attempt_link`: the first attempt uses the link the download started
  with (`run_claimed` asks for it, and a failure there keeps the row and backs off, as
  before). A retry uses it again where links last; where they do not, or the download
  started with none, each retry asks the provider for a new one.
- The `download_queue.download_url` column stays, `NOT NULL`, holding `''` for a
  provider without lasting links. No migration.

Left alone, on purpose: the CLI's `download` and `queue add` commands and the `server`
command's transfer watcher still build Put.io's link from the client they hold; they move with the
CLI (T020). `GET /putio/files/{id}/download` and the local download route ask for a link
when called, which is right for both kinds.

For the provider step: a failed `download_link` when a download starts keeps the row and
tries again later, whatever the reason. Real-Debrid's permanent reasons (error codes 22,
24, 35) have to come back as errors that `is_transient` calls permanent, or such a row is
retried for ever. And a waiting reason for "the provider is refusing links" (rate limit,
too many active downloads) belongs with the provider, not here: Put.io never produces it.

### Ids (built: the type, the tables, then the models and repositories)

**Why not in this step.** About 450 places in 200 files type an id as `i64`: the
`Provider` trait's own models (`FileEntry.id`, `parent_id`, `Transfer.id`, `file_id`),
every repository in `putio-sync-db`, the download manager's maps and events, the API's
path parameters and JSON, the CLI's arguments, the *arr service, the doctor, the pipeline.
Twenty tables hold a `file_id` or `transfer_id`, eight of them as the row id. Changing
all of it in one commit, with a migration of a live database inside it, is the risky big
step. The facts the design needs are pinned by `putio-sync-db/tests/remote_id_storage.rs`
instead, against today's schema.

**The type.** `RemoteId` becomes a number or a text: `Num(i64)` for Put.io, always;
`Text` for a provider whose ids are not numbers. A text id always starts with its
provider's short name and a colon (`rd:…`), for two reasons: SQLite would turn a text id
made only of digits into a number (`"0123"` becomes `123`; pinned), and the prefix keeps
ids apart if several providers are ever allowed at once, so neither answer to that
decision is foreclosed. `RemoteId` stops being `Copy` (a clone of a shared string).

**JSON, routes, CLI, events.** A number id is written as a JSON number and a text id as
a JSON string; either is read. Put.io's JSON does not change by a byte: numbers stay
numbers in the API, in `EVENTS.md` payloads and in what plugins and hooks receive. A
path parameter or CLI argument made of digits is a number id, anything else a text id.
Before any of it moves, tests pin today's JSON for the queue, downloads, history,
transfers, transfer choices, the Library check and one event, so the move is checked
against them.

**The database, and the downgrade answer.** No column changes type.

- *Twelve tables* declare the id `INTEGER` without it being the row id (`downloads`,
  `download_history`, `download_queue`, `arr_items`, `arr_item_files`,
  `transfer_choice_files`, `pipeline_items`, `pipeline_item_files`, `release_checks`,
  `release_reports`, `storage_run_files`, `verify_problems`). SQLite stores a number
  there as a number and a prefixed text as text, and `UNIQUE` and the indexes work for
  both (pinned). These need **no migration**. `RemoteId` binds as an integer or a text
  and reads back by the stored value's type.
- *Eight tables* key on the id as `INTEGER PRIMARY KEY`, which is SQLite's row id and
  refuses text (pinned): `download_sources`, `transfer_origins`, `rule_decisions`,
  `stream_files`, `organise_moves`, `pipeline_holds`, `transfer_choices`,
  `pipeline_deferred_deletes`. Each is rebuilt with the key declared `INT PRIMARY KEY`:
  the same name, the same values, numbers still numbers, `ON CONFLICT(file_id)` still
  working, but an ordinary unique column that also takes text (pinned). The rebuild is
  the pattern `migrate_pipeline_steps_checks` uses: in one transaction, create the new
  table, copy every row, drop, rename, recreate the indexes; skipped when the table's
  SQL already says `INT PRIMARY KEY`, so it can run any number of times.
- **Downgrade works for a Put.io install**, after either kind of table: every value is
  the integer it was, every column and table name is the same, and the earlier binary's
  `CREATE TABLE IF NOT EXISTS` leaves the rebuilt tables alone. What an earlier binary
  cannot read is a row with a text id, and those exist only after another provider has
  been chosen, which that binary cannot do either.
- The migration test builds a database with `origin/main`'s schema (a copy of its
  `schema.rs` statements kept in the test), puts rows in all twenty tables, opens it
  with the new code, and checks every row, every index and `PRAGMA foreign_key_check`;
  then opens it a second time, and then runs the old statements over it again.

**Order of work**, each compiling with Put.io unchanged:

1. *Built.* The JSON pin tests (no code change).
2. *Built.* `RemoteId` as number-or-text with its JSON and SQLite forms and tests; the
   Put.io implementation turns it back into a number at its edge and answers "not a
   Put.io id" for a text one, before any request is made.
3. *Built.* The eight rebuilds, with the migration test. Nothing writes text yet.
4. The trait's models (`FileEntry.id`, `parent_id`, `Transfer.id`, `file_id`,
   `save_parent_id`) and the `putio-sync-db` repositories and models take `RemoteId`.
5. The download crate (maps, events, queue), then the API and *arr service, then the
   doctor, pipeline and CLI.

### Ids, as built (step 3)

**`RemoteId`** (`putio-sync-client/src/provider.rs`). A number or a `provider:id` text;
the two forms are private, so a text id cannot be made without a prefix. `From<i64>`,
`RemoteId::text(provider, id)`, `FromStr` (digits are a number, `provider:id` a text,
anything else an error), `number()`, `putio()` (the number or an error), `provider_id()`.
It is no longer `Copy`, and `as_i64()` and `From<RemoteId> for i64` are gone: there is
no call left that could panic on, or cut short, a text id. JSON: a number id is a JSON
number, a text id a string; reading takes either. SQLite (cargo feature `sqlite`, so the
client crate takes on `sqlx` only for the database crate): a number binds as an integer,
a text id as text, and a value is read back by its stored type; a stored text that is
not `provider:id` is an error.

**The migration** (`Database::migrate_id_keys`, after the tables are created and before
the indexes). For each of the eight tables whose stored SQL says `INTEGER PRIMARY KEY`:
create `<table>_new` from the current statement, check that every old column has a place
in it, copy every row in key order, check the row counts agree, drop, rename, and run
the stored SQL of the table's own indexes and triggers again. All eight in one
`BEGIN IMMEDIATE` transaction with a `foreign_key_check` before the commit; any error
rolls all of it back and the database does not open. The key is declared
`INT PRIMARY KEY NOT NULL`: `NOT NULL` because, unlike the row id, an ordinary primary
key in SQLite would otherwise take a NULL.

*What changes for a Put.io install:* the stored SQL of eight tables and one automatic
index each. Every row, value, storage type, column name, index and trigger is the same;
rows come back in key order as before, because the copy is in key order (new rows after
the rebuild come back in the order they were written where a query has no `ORDER BY`;
every listing query on these tables has one).

*Downgrade.* The previous version opens a rebuilt database: its
`CREATE TABLE IF NOT EXISTS` and `CREATE INDEX IF NOT EXISTS` statements change nothing,
and its writes (`ON CONFLICT(file_id)`, `INSERT OR IGNORE`) hit the same conflicts. The
migration test runs those statements, as they are on `origin/main`, against the rebuilt
database. It does not run the previous binary itself.

**What was left on numbers after step 3.** Everything that holds an id between the
trait and the database. That was T026, and is the next section.

### Ids, the models and repositories (step 4, T026)

Everything a provider with text ids passes through holds a `RemoteId`: the trait's
models (`FileEntry.id` and `parent_id`, `Transfer.id`, `file_id` and `save_parent_id`),
every `putio-sync-db` model and repository (no column, table or index changes), the
events, the download manager (its maps of running downloads and stop signals, the tree
walk, verify, the transfer watcher), storage, the pre-check, the plugin and hook
payloads, the API (path parameters, query filters, request and response JSON), the
*arr service's file and transfer ids, the Library check, the pipeline's item keys
(`transfer:<id>`, `file:<id>`), deferred deletes and holds, and the CLI's
`queue pause`, `resume`, `remove` and `priority`.

*How.* A repository method takes `impl Into<RemoteId>`, so a caller with a number still
passes a number; a list is `&[RemoteId]`. Every `IN (…)` list is bound, none is
formatted into the SQL. An id in a log line is written with `RemoteId::log()`, which
records a number as a number, so a JSON log keeps `"file_id":7`. Ordering is the
type's: numbers in numeric order, before any text.

*What a Put.io install sees:* nothing. JSON, events, hook and plugin payloads, log
fields and the database hold the same numbers in the same places. Pinned by
`putio-sync-api/tests/id_json.rs` and the CLI doctor test (both written in step 3 and
not changed), and by three added here: `putio-sync-api/tests/id_text.rs` (a text id
is a string in the queue's JSON, addresses a row in a path, and gets "is not a Put.io
id" from a Put.io-only route), `putio-sync-core/tests/id_log.rs` (the log field), and
a unit test in `putio-sync-pipeline/src/locate.rs` (the hook's `putio_id`).

**What stays on numbers, for good, and where the edge is.** Each converts with
`RemoteId::putio()` (an error) or `number()` (skip, or "cannot tell"); none panics or
cuts a text id short.

- `PutioApiClient`'s own methods and `cleanup.rs`: they are Put.io's API.
- Config: `remote_parent_id`, `parent_folder_id`, the watch folders' `parent_id`.
  Folders on Put.io; another provider's place for new transfers is step 6's.
- The *arr service's category folders (it makes them on Put.io), organise's folder ids
  and moves, the Mp4 step, the subtitle lookup (`MediaRequest.putio_file_id`).
- DLNA, the file manager's upload watcher, the doctor's "is the file gone from Put.io"
  check (a text id gives "cannot tell", not "gone").
- The API's transfer retry, re-add and clear-finished, and the ids in their answers:
  behind `require_putio`, with 400 "… is not a Put.io id" for a text id.
- The CLI commands that call Put.io themselves: `list`, `download`, `delete`,
  `queue add`, `transfers cancel` and `retry`.
- Row ids (`download_queue.id`, pipeline steps and attempts, verify runs) and
  Radarr's and Sonarr's own ids were never provider ids.

**What a provider still needs before it can be written** (T016 to T018): the
capability gates in front of the list above, so a feature says "not on this provider"
before it reaches an edge; the choice of provider in config, sign-in and setup; where
new transfers go on a provider without folders; and the provider itself.

## Open decisions (the owner's; step 1 forecloses none)

1. **One provider per install, or several at once?** Decided 2026-11-29: one provider
   per install (`[provider] name`, step 5). The notes below are why it was a question.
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
3. **Which provider first?** Decided 2026-11-29: Real-Debrid. The notes below are why it
   was a question.
   - Premiumize is nearest Put.io (folders, links on the item, a transfer for every kind
     of source), so it tests the interface least and ships soonest.
   - Real-Debrid has the most users and is the furthest (no tree, two-step links, file
     selection, string ids), so it tests the interface most.
   - TorBox and AllDebrid sit between.

## Step 5 (built): what a provider cannot do, and choosing one

**Choosing.** `[provider] name` in the config file, default `putio`; a file without the
section is unchanged, and the section is left out when saving while it is the default.
A name this version does not have is a config error (`Config::validate`): `server` and
`daemon` do not start, and both say which names are supported. The key is read once at
startup (it is in `RESTART_ONLY`) and is not on the Settings page. The provider is built
in one place, `putio_sync_core::provider::connect`, from the row the name has in
`putio_sync_client::registry::PROVIDERS`. Adding a provider is one row there and one arm
in `registry::connect`; nothing else lists provider names.

**Gating.** `Feature` names the ten things a provider may lack, each tied to one field
of `Capabilities`. `require(provider, feature)` asks the capability; `putio_for` asks it
and then for the Put.io client, for code that is written against Put.io. Both fail with
`ClientError::NotAvailable`, whose message is "<feature> is not available with this
provider (<name>)".

| Where | What it does for a missing feature |
|-------|------------------------------------|
| API | 501 with the usual `{error}` body, before anything is stored or sent |
| CLI | the command stops with one translated line naming the provider |
| Doctor | the check is skipped with a reason, not failed |
| Daemon and server jobs | not started; one log line each at startup |
| Web UI | the control is switched off with the reason as its tooltip, from `provider.capabilities` in `GET /status` |

Gated in the API: retry, re-add, retry several and clear transfers; search; a path
lookup in the file list; adding a transfer into a folder or from a `.torrent` file;
empty-folder cleanup; the watch-folder scan; the Radarr/Sonarr category folder;
organising. Put.io has every capability, so none of this changes for it.

**The stand-in.** `putio_sync_client::testing::FakeProvider` (cargo feature `testing`,
switched on only from `[dev-dependencies]`) has text ids, no folders, links that run
out and one capability. It is not in the registry, so no config can name it.

**Left for the first other provider (T018).** The daemon crate, the watch-folder
uploader, MP4 conversion, DLNA, the pipeline's Put.io steps and the one-shot CLI
commands still build a Put.io client themselves; each is behind a gate, so they are
off, not wrong, for another provider. Sign-in and the setup wizard know only Put.io's
sign-in, and there are no credential fields for another provider. A search or retry
written against the provider interface, where a provider has one. Which HTTP statuses
mean "this link has run out" (today any 4xx but 408 and 429 ends a download without
another try, so a link that answers 410 is not asked for again).

### Step 6 (built, T018): Real-Debrid, experimental

Built from the public API documentation and tested against mock servers only. No real
account was used, so everything below that the documentation does not settle is an
assumption, listed at the end.

- **Provider** (`putio-sync-client/src/realdebrid.rs`): registered as `real-debrid` with
  no capability (`Capabilities::default()`). Ids are `rd:<torrent>` for a torrent,
  `rd:<torrent>:<file number>` for a file and `rd:<torrent>:d<n>` for a folder inside a
  torrent. The file tree is made from the torrents' own paths; there are no account
  folders. Adding a magnet (or a `.torrent`) is followed by `selectFiles` with `all`,
  only for torrents this process added; a magnet still being read is chosen at the next
  list. A download link is `unrestrict/link` for the file's hoster link, asked for each
  time; the hoster links are matched to the chosen files by order and checked against
  the file's name and size, and a mismatch is refused, not downloaded. Deleting a file
  marks it in memory and deletes the torrent with its last chosen file. Cancel refuses a
  finished torrent. The token goes to the API host only, never to the download host.
- **Errors**: codes that will not pass (9, 14, 15, 16, 20, 22, 24, 28, 29, 30, 35) become
  `ClientError::Refused`, which the downloader does not retry (the queue row is failed)
  and the API answers 409. Rate limit (5, 34, HTTP 429) and busy (17, 18, 19, 21, 23, 25,
  36, HTTP 503) are waited out up to three times, then left to the usual retry. A client
  limiter keeps under 240 requests a minute (the documented limit is 250).
- **Links that are gone**: a 410 or 404 from the download host asks for one new link in
  the same attempt, only where `download_links_expire` is true. Put.io is as it was.
- **Sign-in**: a pasted API token, checked with `GET /user`, saved as `[auth] token`.
  `putio-sync login` and the setup API (`/setup/putio/token`) take it. The device sign-in
  is not built.
- **Running**: `putio-sync server --download` starts the queue workers and the sync loop
  on the API's download manager for a provider other than Put.io. `putio-sync daemon`
  and its browser wizard are Put.io's until T020 and say so; the token is not sent to
  Put.io by `daemon`, the setup probe, `status`, `setup` or `free-space`.
- **`PUTIO_SYNC_REAL_DEBRID_URL`**: another API address, read by debug builds only, for
  tests and for running against a mock.

**Assumed, not confirmed with a real account**, and what happens if wrong:

| Assumption | If it is wrong |
|---|---|
| A torrent's `links` are in the order of its chosen files | The name and size check refuses the link; the file fails, nothing wrong is saved |
| A torrent packed by Real-Debrid into one archive has one link | Refused the same way |
| An empty torrent list answers 204 | A 200 with `[]` is read too |
| `X-Total-Count` gives the number of torrents | Without the header paging stops at a short page; with a wrong one, at an empty page |
| `selectFiles` answers 202 or 204, adding answers 201 | Any 2xx is taken |
| The download host needs no token | Downloads fail with 401/403 and are retried, then failed |
| A download link stays good for the length of one download | A 410 or 404 asks once for a new link; more than that fails the attempt and the retry asks again |
| A link works only from the address that asked for it | Said in the docs; nothing in code depends on it |
| Error codes and their meanings are as documented | An unknown code is treated as passing and retried |

**Left**: Real-Debrid's device sign-in; the daemon and the wizard for it (T020); Radarr
and Sonarr categories without folders; `.torrent` upload through the API (the provider
takes one, the API's gate is still `Feature::Upload`); deletion marks kept across a
restart; a check of all of the above against a real account.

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

## Files (step 2, links)

- `putio-sync-client/src/provider.rs` (`lasting_links`, `link_to_keep`), `lib.rs`
- `putio-sync-download/src/manager.rs` (`attempt_link`, the sync's queue write),
  `verify.rs`; `putio-sync-api/src/routes/system/library.rs`
- Tests: `putio-sync-download/tests/download_links.rs` (new),
  `putio-sync-db/tests/remote_id_storage.rs` (new), one more unit test in `provider.rs`.
  Changed: one assertion in `putio-sync-download/tests/provider_seam.rs`, whose provider
  does not say its links last, so its queue rows now hold no link.

## Files (step 3, ids)

- `putio-sync-client/src/provider.rs` (`RemoteId`, the Put.io edge), `lib.rs`,
  `Cargo.toml` (feature `sqlite`)
- `putio-sync-db/src/schema.rs` (the eight keys, `ID_KEYED_TABLES`), `lib.rs`
  (`migrate_id_keys`, `rebuild_id_key`), `Cargo.toml` (the client as a dev-dependency)
- Tests: `putio-sync-api/tests/id_json.rs` (new), `putio-sync-db/tests/id_key_migration.rs`
  (new), one test added to `putio-sync-cli/tests/doctor.rs`, five unit tests in
  `provider.rs`. Changed: `remote_id_storage.rs` (the row-id fact is shown on a table
  declared as before, the real ones being rebuilt), and `as_i64()` calls in the test
  providers of `provider_seam.rs` and `download_links.rs` and in one unit test.

## Files (step 4, ids in the models)

- `putio-sync-client`: `models.rs`, `provider.rs` (`RemoteId::log`, `Default`,
  comparison with a number), `files.rs`, `transfers.rs`, `delete.rs`, `path.rs`
- `putio-sync-db`: every repository and `models.rs`; `Cargo.toml` (the client is a
  regular dependency)
- `putio-sync-core` (events), `-download`, `-storage`, `-precheck`, `-plugins`,
  `-hooks`, `-pipeline`, `-arr`, `-doctor`, `-file-manager`, `-dlna`, `-daemon`,
  `-api`, `-cli`: id types, and the edges listed above
- Tests added: `putio-sync-api/tests/id_text.rs`, `putio-sync-core/tests/id_log.rs`,
  one unit test in `putio-sync-pipeline/src/locate.rs`. Existing tests changed only
  where they build or compare an id (`7` to `7.into()`, or `.number()` on a result).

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
