# Feature 063: Library reconciliation

**Roadmap**: 063 · **Status**: built

## Problem

putio-sync knows what is on Put.io, what it downloaded and what Radarr/Sonarr asked for,
but in three places: the Put.io page, the history and Local files, and the *arr items.
Nothing puts them side by side, so a file that was never downloaded, a download that is
short, or a Put.io copy that should have been deleted stays unnoticed.

## What it does

A **Library check** page (`#/library`) and a doctor check compare Put.io, the download
folder and what Radarr/Sonarr hold, and list what disagrees. Each row has one fix. The
comparison only reads; a fix happens when the user picks it.

## User stories

- **US1** I see every file on Put.io that should be here and is not, and can download it.
- **US2** I see downloads that are incomplete or fail their integrity check, and can queue
  them again.
- **US3** I see files that were downloaded in full and should have been deleted from
  Put.io, and can delete them there after being asked.
- **US4** I see downloaded files Put.io no longer has, when I keep files on Put.io.
- **US5** I see what finished for Radarr or Sonarr and was never imported, with a link to
  the app.
- **US6** The doctor tells me when there is something on that page.

## Requirements

- **FR-001** The comparison changes nothing: no queue row, no history row, no file, no
  Put.io call other than the listing.
- **FR-002** A file in progress is not a disagreement: queued, downloading or paused; in a
  transfer held by the release check; with Radarr/Sonarr; or created on Put.io less than
  two sync intervals (at least 15 minutes) ago. These are counted as "in progress".
- **FR-003** A file a rule leaves out is not missing: a folder rule or preset, the blocked
  extensions, the allow and block globs, a filter plugin's recorded decision, stream mode,
  or a 070 file choice. A file chosen in 070 is wanted even when a filter would skip it.
  These are counted as "left out".
- **FR-004** Each row has at most one fix, and a fix applies only to rows of the last
  comparison that offer it. Each row is looked at again before anything is done.
- **FR-005** `delete_putio` needs `"confirm": true` in the request, and the page asks
  first. It never deletes a file unless its download is recorded as completed, nothing is
  queued for it, the pipeline is not holding its delete, and the local file is there with
  Put.io's size.
- **FR-006** The page reads the last comparison and calls nothing. Put.io is listed only
  by **Refresh**, `POST /library/refresh`, `putio-sync doctor --library`, or a doctor run
  (which already lists the account, so the check adds no calls).
- **FR-007** The page shows the comparison's age. A refresh within a minute of the last,
  or during one, returns the comparison there is.
- **FR-008** When the listing is incomplete (a folder failed, or the walk was cut short),
  nothing is reported as gone from Put.io, and the page says so.
- **FR-009** Bulk actions use the row selection of 008: a checkbox per row, Select all,
  one button. At most 200 rows per request; at most 500 rows of a kind are sent.

## Kinds

| Kind | Listed when | Fix | Doctor |
|---|---|---|---|
| `not_downloaded` | On Put.io; no queue row, no completed download, no file of that name and size in the download folder; not left out, not in progress | `download` | warning |
| `incomplete` | The queue row failed (`queue_failed`), the download stopped (`stopped`), or the file on disk is not the recorded size (`wrong_size`) | `requeue` (`download` for `stopped`) | warning |
| `failed_check` | An open 034 problem that is not being downloaded again: `mismatch`, `unreadable`, `gave_up` | `requeue` | warning |
| `left_on_putio` | Delete after download is on for the file's folder; downloaded in full; still on Put.io past the grace time; not shared, not streamed, not with an *arr, not held by the pipeline | `delete_putio` | warning |
| `gone_from_putio` | Delete after download is off for the file's folder; downloaded and still on disk; not on Put.io; not removed by the storage budget (033); not an *arr file. Only with a complete listing | none | note |
| `arr_waiting` | An *arr item finished 24 hours ago or more and its files are still in the download folder | a link to the app's queue, when the app is certain | note |

A note is listed but does not make the doctor check a warning: both have ordinary causes.

## Decisions

- **Delete from Put.io** is the fix of `left_on_putio`, a kind the roadmap does not name.
  It is the one case where deleting is what the user's own settings already ask for.
- **`gone_from_putio` has no fix.** The file cannot be downloaded again and deleting the
  local copy is the user's call, on the Local files page.
- **`arr_waiting` uses putio-sync's own *arr items**, not the app's queue: no call to
  Radarr or Sonarr. Seeding, or "Remove completed" off in the app, also keeps an item, so
  it is a note, and 24 hours is the threshold.
- **No config keys and no tables.** The thresholds are constants; the comparison is kept
  in memory and is gone after a restart.
- **A file moved after its download is not reported.** The history has no later path, and
  a renamed or organised file is not a disagreement.
- **The CLI lists and does not fix.** `doctor --library` prints the rows; the fixes need
  the look-again and the confirmation the page has.
- **`download` applies the filters again.** A file a rule now leaves out is skipped, not
  queued.

## Left out, and why

- Asking Radarr/Sonarr for their queues: one more network dependency and a per-app client
  call for what the local items already show.
- A scheduled comparison outside the doctor run: the doctor's interval is the schedule.
- Fixing from the CLI, and a fix for local files with no Put.io copy.
- Files on disk that putio-sync never downloaded: Local files (044) shows them.

## Success criteria

- A comparison of an account that is in sync lists nothing and changes nothing.
- No row for a file that is queued, held, new, with an *arr, or left out by a rule.
- A refresh makes one sign-in call and one `files/list` per folder, and `transfers/list`
  only when a release check is pending or a file choice needs its transfer.
