# Plan: Library reconciliation (063)

## Approach

The comparison is a pure function over data the daemon already has, in the doctor crate,
so the doctor check, the route and the CLI share it.

1. `putio-sync-doctor/src/library.rs`: `Kind`, `Fix`, `Row`, `Library` (the snapshot) and
   `compare(Inputs, stat)`, which classifies each Put.io file and each history row.
   `build` fills `Inputs` from the doctor's Put.io walk (already bounded: four folders at
   a time, a time limit) and the database: completed and unfinished downloads, the queue,
   file choices, filter decisions, stream ids, deferred deletes, freed files, open verify
   problems, pending release checks and *arr items.
2. `checks/library.rs`: the `library` check. It uses the run's walk, stores the snapshot,
   and reports counts with up to 20 items.
3. `Doctor::library`, `refresh_library` (one at a time; at most one a minute) and
   `library_forget` (drop fixed rows without listing again).
4. `routes/system/library.rs`: `GET /library`, `POST /library/refresh`,
   `POST /library/fix`. A fix checks the request, finds each key in the snapshot, looks at
   the row again, then uses what exists: `enqueue_tree`, `retry_files`, `add_redownload`,
   `DownloadManager::delete_remote`.
5. `ui/library.js` (sections, reasons, which keys a fix may carry) and
   `ui/pages/library.js` (the page): a card per kind with the 008 selection bar.
6. `putio-sync doctor --library [--json]`.

## Classification order (a Put.io file)

queue row pending/downloading/paused → in progress; failed → `incomplete`; completed
download → `failed_check`, `incomplete` (wrong size), `left_on_putio`, or in sync; under a
transfer the release check holds → in progress; with an *arr → in progress or left out;
file choice, filter decision, stream mode, rules → left out; newer than the grace time →
in progress; same name and size in the download folder → in sync; unreadable disk → in
progress; unfinished download → `incomplete`; else `not_downloaded`.

## Files

- `putio-sync-doctor/src/library.rs`, `library/tests.rs`, `checks/library.rs` (new);
  `checks/mod.rs`, `report.rs`, `lib.rs`; `tests/library.rs`
- `putio-sync-api/src/routes/system/library.rs` (new), `routes/system/mod.rs`, `lib.rs`,
  `ui.rs`; `tests/library.rs`, `tests/ui/library.test.mjs`, `tests/ui_assets.rs`
- `putio-sync-api/ui/library.js`, `ui/pages/library.js` (new); `app.js`, `index.html`,
  `pages/doctor.js`; the catalogs in `ui/i18n/`
- `putio-sync-cli/src/commands/doctor.rs`, `cli.rs`, `main.rs`; `tests/doctor.rs`; the
  catalogs in `i18n/`
- `site/book/src/web-ui.md`, `advanced.md`, `commands.md`; `CHANGELOG.md`; `ROADMAP.md`

## Risks

- **A false "not downloaded"** would invite a duplicate download. Every in-progress and
  left-out state is checked first and unit-tested; the `download` fix goes through
  `enqueue_tree`, which skips what is queued or downloaded, and applies the rules again.
- **A wrong Put.io delete** cannot be undone. The row is offered only with a completed
  download and an exact-size local file, the request needs `confirm`, each row is checked
  again, and `delete_remote` checks the download row once more.
- **A large account**: the walk is the doctor's, with its limits; an incomplete walk
  turns off `gone_from_putio`. Rows are capped per kind.
- **Other deletes are not recorded**: a file deleted on the Put.io page whose local copy
  stays shows as `gone_from_putio` when delete after download is off. It is a note.
