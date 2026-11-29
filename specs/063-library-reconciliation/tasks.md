# Tasks: Library reconciliation (063)

## Phase 1: Comparison

- [x] T001 `library.rs`: `Kind`, `Fix`, `Row`, `KindCounts`, `Library`
- [x] T002 `compare`: Put.io files, in the order of the plan
- [x] T003 `compare`: history rows gone from Put.io; *arr items never imported
- [x] T004 Unit tests: every kind, every left-out and in-progress case, the delete rules,
  the row cap
- [x] T005 `build`: inputs from the walk and the database

## Phase 2: Doctor

- [x] T006 The `library` check; the snapshot is kept
- [x] T007 `Doctor::library`, `refresh_library`, `library_forget`
- [x] T008 Tests: a run, a refresh (calls counted, nothing changed), a failed sign-in

## Phase 3: API

- [x] T009 `GET /library`, `POST /library/refresh`
- [x] T010 `POST /library/fix`: validation, `confirm`, the look-again for each fix
- [x] T011 Tests: token, read calls nothing, each fix, refused requests, skipped deletes

## Phase 4: Web UI and CLI

- [x] T012 `ui/library.js` and its node test
- [x] T013 `ui/pages/library.js`; registered in `ui.rs`, `app.js`, the nav; a link from
  the Doctor page
- [x] T014 `putio-sync doctor --library [--json]` and tests
- [x] T015 Strings in the 34 UI and 34 CLI catalogs

## Phase 5: Docs

- [x] T016 Book: Web UI, Doctor table, the `doctor` command
- [x] T017 CHANGELOG, ROADMAP
