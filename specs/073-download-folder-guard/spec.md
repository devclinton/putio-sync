# Feature Specification: Download folder guard

**Feature Branch**: `feat/073-download-folder-guard`

**Created**: 2026-12-02

**Status**: Draft

**Input**: User description: "073 Download folder guard. When the download folder sits on a
NAS share or mounted volume that is not mounted (at daemon start, or it drops mid-run),
putio-sync today creates the path on the container or root disk, its free-space check
reports that disk's space, files download there, and with delete from Put.io after
download on the Put.io copies are deleted. When the share is mounted again the files are
hidden underneath it: data loss. Goal: fail closed. Hold the queue, delete nothing, say
why on Status, Queue and Doctor, notify, and resume on its own once the folder is back."

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Nothing downloads into a folder that isn't the real one (Priority: P1)

A home-server owner keeps the download folder on a NAS share. One morning the share is not
mounted: the NAS rebooted before its disks were ready, or a network share dropped. Today
putio-sync makes a fresh, empty folder at the same path on the system disk, downloads into
it, and deletes the Put.io copies. When the share comes back, those files are hidden under
it and the Put.io copies are gone.

With this feature, putio-sync sees that the folder is not the real one and holds every
download. Nothing is written, nothing is deleted from Put.io, and the queue waits.

**Why this priority**: this is the data loss. Everything else in this feature only explains
it or makes recovery smoother.

**Independent Test**: point the download folder at a path that is missing, or at an empty
folder without the marker, queue a file with delete after download on, and run the queue.
No file is written, no folder is created, and Put.io receives no delete.

**Acceptance Scenarios**:

1. **Given** the download folder does not exist, **When** the queue runs, **Then** no
   download starts, the folder is not created, and no Put.io file is deleted.
2. **Given** the download folder exists but is not the real one (see FR-003), **When** the
   queue runs, **Then** no download starts and no Put.io file is deleted.
3. **Given** a download is running, **When** the folder disappears mid-run, **Then** the
   running download stops with its partial file kept where it was, no further downloads
   start, and its Put.io copy stays.
4. **Given** the download folder is the real one, **When** the queue runs, **Then**
   downloads behave exactly as they do today.

---

### User Story 2 - The owner can see why and what to do (Priority: P2)

The owner opens the web UI and sees, without digging, that downloads are held because the
download folder is missing or not the real one, which path it is, and what to do: mount the
share, check the container's volume, or confirm the folder.

**Why this priority**: a silent hold looks like a stuck app. The owner needs to know it is
deliberate and how to end it.

**Independent Test**: with the guard holding, open Status, Queue and Doctor, and run
`putio-sync status`. Each names the folder, the reason and the fix.

**Acceptance Scenarios**:

1. **Given** the guard is holding, **When** the owner opens Status, **Then** the headline
   says downloads are held because the download folder is not available, and links to the
   fix.
2. **Given** the guard is holding, **When** the owner opens the Queue page, **Then** the
   waiting reason (066) names the folder and the reason.
3. **Given** the guard is holding, **When** Doctor runs, **Then** its Download folder check
   is a Problem with the reason and the fix, in plain words.
4. **Given** the guard starts holding, **When** notifications or event hooks are set up,
   **Then** one "download folder unavailable" event is sent, and one "download folder back"
   event is sent when it ends. No repeated events while it stays held.

---

### User Story 3 - It recovers on its own (Priority: P3)

When the share is mounted again, downloads resume without a restart and without the owner
doing anything in putio-sync.

**Why this priority**: the app runs unattended. Needing a restart after every NAS hiccup
would undo the point.

**Independent Test**: start held with the folder missing, then create or mount it with its
marker. Within one check interval the hold ends and the queued file downloads.

**Acceptance Scenarios**:

1. **Given** the guard is holding, **When** the real folder comes back, **Then** downloads
   resume within the check interval, with no restart.
2. **Given** the owner has fixed the folder by hand and pressed **Check now** in Doctor or
   on Status, **When** the check passes, **Then** the hold ends at once.

---

### User Story 4 - Setting it up and turning it off (Priority: P3)

An owner whose download folder is a plain local folder, or who moves it on purpose, can
confirm the new folder as the real one from Settings, the CLI, or by creating the marker
by hand. The marker can also be turned off.

**Why this priority**: the guard must never be a trap for people who moved their folder
deliberately.

**Independent Test**: change the download folder to a new empty folder. The guard holds and
offers **Use this folder**; choosing it writes the marker and downloads go ahead.

**Acceptance Scenarios**:

1. **Given** the owner changes the download folder in Settings, **When** the new folder
   has no marker, **Then** Settings asks whether to use it as the download folder. Yes
   writes the marker; no leaves the setting unchanged.
2. **Given** the setup wizard finishes, **When** it saves the download folder, **Then** it
   writes the marker there.
3. **Given** the owner turns the marker check off, **When** the folder exists but has no
   marker, **Then** downloads go ahead. The "must exist, never created" rule stays on.

### Edge Cases

- The download folder exists but is empty because the share is not mounted (Docker or
  Unraid made an empty folder in its place). The marker check catches this; the exists
  check alone does not.
- The marker is deleted by hand, or by a cleanup tool. The guard holds and says the marker
  is missing; **Use this folder** puts it back.
- The folder is there but cannot be written (read-only remount, permissions). This is held
  the same way with its own reason, and no Put.io delete happens.
- Folder rules or Radarr/Sonarr categories place files in subfolders. Subfolders are still
  created as needed. Only the download folder itself must already exist.
- Stream mode, where nothing is downloaded, is not held.
- The check itself must not hang on a network share that has stopped responding. A check
  that does not answer in time counts as unavailable.
- A config change to the download folder applies without a restart (hot reload); the guard
  checks the new folder before the next claim.
- Windows drive letters, UNC paths and macOS external volumes are handled the same way.
- Watch folders are not checked by this feature. The docs say so.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Before any queued file is claimed, putio-sync MUST confirm that the download
  folder is available (FR-002 to FR-004). While it is not, no file is claimed, no folder is
  created, no file is written, and no Put.io file is deleted, whether the delete comes after
  a download or from deferred deletes. Storage free-up already deletes only files whose
  local copy it can see, so a missing folder deletes nothing there either.
- **FR-002**: The download folder MUST already exist. putio-sync MUST NOT create the
  download folder itself, or any missing folder above it. It MAY still create subfolders
  inside an available download folder.
- **FR-003**: When the marker check is on, the download folder MUST contain the marker file
  (`.putio-sync-folder`). The marker check is on by default. On the first start after
  upgrading, putio-sync writes the marker by itself only when the folder already holds at
  least one file the database recorded as downloaded there. That proves it is the real
  folder. Otherwise it holds and asks (FR-010).
- **FR-004**: The download folder MUST be writable. A folder that cannot be written holds
  the queue with its own reason.
- **FR-005**: The guard MUST be checked at start, before each claim (no more than about once
  a second, sharing the existing download pause), and before each Put.io delete. A check
  that has not answered within a few seconds counts as unavailable.
- **FR-006**: A download in progress when the folder becomes unavailable MUST stop, keep
  whatever partial file it can, leave its queue row to be retried, and keep its Put.io copy.
- **FR-007**: The hold MUST end on its own within one check interval once the folder is
  available again, with no restart. Doctor and Status MUST offer **Check now**, which ends
  it at once if the check passes.
- **FR-008**: The hold reason MUST appear on Status (headline), on the Queue and Active
  pages' waiting reason (066), in `putio-sync status`, and in a Doctor Download folder check
  as a Problem. Each says which folder, which rule failed (missing, no marker, not
  writable), and the fix.
- **FR-009**: Starting and ending a hold MUST each emit one event (for hooks, plugins and
  notifications) and one log line with the folder and reason. Repeated failed checks during
  one hold MUST NOT repeat the event.
- **FR-010**: The setup wizard MUST write the marker into the folder it saves. Settings and
  the CLI MUST offer to write it (**Use this folder** / `putio-sync folder confirm`) when the
  folder is changed or the marker is missing.
- **FR-011**: The marker check MUST have a config setting to turn it off. The setting applies
  without a restart. The exists and writable rules cannot be turned off.
- **FR-012**: The free-space checks (the 064 pause and the space floor) MUST measure the
  download folder's own volume, and MUST NOT fall back to a parent folder's volume when the
  download folder is missing.
- **FR-013**: Metrics MUST show whether the guard is holding, with the reason as a label
  from a closed set (missing, marker, unwritable).
- **FR-014**: All new UI and CLI text MUST go through translation for every UI language. The
  docs MUST gain a section on the guard: what it protects against, the marker, how to move a
  download folder, and that watch folders are not covered.

### Key Entities

- **Download folder status**: available, or held with a reason (missing, no marker, not
  writable, check timed out), the folder path, and when the hold started.
- **Marker file**: a small file in the download folder that says "this is putio-sync's
  download folder". Its only job is to be present. It holds no secrets.
- **Hold event**: folder unavailable / folder back, with the path, the reason and how long
  the hold lasted.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: With the download folder missing or unmarked, a test run with delete after
  download on writes 0 files, creates 0 folders and sends 0 Put.io deletes.
- **SC-002**: When the folder comes back, queued downloads resume within 5 seconds with no
  restart and no action in putio-sync.
- **SC-003**: An owner who opens the web UI while the guard is holding can say why downloads
  stopped and what to do from the Status page alone, without opening logs.
- **SC-004**: On an existing install whose folder is mounted, upgrading causes no hold and
  needs no action from the owner when it has downloaded at least one file there before.
- **SC-005**: The check adds no noticeable load on the NAS: at most one small filesystem
  check per second while downloads run, and no measurable change to idle memory.

## Assumptions

- The hold reuses the existing download pause (064: download windows and low free space),
  so running downloads and the waiting-reason line behave the same as for those pauses.
- The container default download folder stays `/downloads`; the marker goes in that folder.
- Detecting a mount point is not used as a rule, because a plain local folder is a valid
  download folder and mount detection differs across Linux, macOS and Windows. The marker
  covers the mount case on all three.
- Stream mode is not held. The CLI's one-off `download --download-dir DIR` may create a `DIR` the
  user typed on that command line, and the marker rule does not apply to it. The configured
  download folder is never created.
- Watching mounts as they change (inotify and similar) is out of scope. The once-a-second
  check is enough.
- Watch folders are out of scope beyond a note in the docs.
