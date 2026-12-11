# Feature Specification: Stalled-transfer policy

**Feature Branch**: `feat/074-stalled-transfer-policy`

**Created**: 2026-12-10

**Status**: Draft

**Input**: User description: "074 Stalled-transfer policy. Builds on 007 (stall detection,
one `transfer.stuck` event, the Transfers page badge, manual re-add; automatic re-add was out
of scope there). On the live NAS two Put.io transfers sat for 13 and 26 days (availability
0% and 99%). The Doctor warned every hour and the log said 'Transfer stalled' every sweep,
but nothing resolved them; one was a Sonarr grab, so Sonarr waited instead of trying another
release. Stall state is in memory only, so the weekly restart resets the clock. Goal: a
stalled transfer is resolved by a policy the user chooses instead of sitting forever."

## Context

- Feature 007 recognises a stalled transfer: a downloading transfer whose bytes have not
  moved for `[transfers] stall_threshold_hours` (default 6). It badges the transfer with how
  long and why (availability below 100%, no peers, no progress), counts stalls on
  `/metrics`, sends one `transfer.stuck` event, and offers **Re-add** and **Copy magnet** by
  hand. Doing anything automatically was out of scope.
- Evidence from the live NAS (2026-12-10): two transfers 13 and 26 days old, never resolved.
  The Doctor reported them on each of 184 hourly runs; the log repeated "Transfer stalled"
  on every sweep. One belonged to a Sonarr grab, so Sonarr kept waiting for a release that
  would never finish instead of searching for another.
- The stall clock lives in memory. The Monday backup restart reset it, so the 26-day
  transfer showed "no data for 34 h".
- The same problem is the most common complaint about comparable tools (one stuck item
  holds up the queue: rdt-client #1033, #1065; putioarr #30, #32).
- Retry on Real-Debrid (071) already deletes a torrent and adds it again from its hash; on
  Put.io, 007's re-add cancels and adds again from the magnet.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A Radarr/Sonarr grab that stalls is handed back to the arr (Priority: P1)

Sonarr grabs an episode, putio-sync adds it to Put.io, and the torrent stalls at 0%
availability. Today Sonarr waits forever. With this feature, once the transfer has been
stalled for the give-up time (default 7 days), putio-sync cancels the transfer, marks the
arr item failed with the reason "stalled on Put.io for 7 days (availability 0%)", and the
arr blocklists that release and searches for another, the same way a release rejected by
the pre-check is handled today.

**Why this priority**: this is the case that cost the user an episode. The arr can only try
another release once putio-sync lets go of this one.

**Independent Test**: against a stand-in provider and a stand-in Sonarr, add an arr item
whose transfer never gains bytes, move time past the threshold and the give-up time, and
check that the transfer is cancelled, the item is failed with the stall reason, and Sonarr
receives the blocklist call.

**Acceptance Scenarios**:

1. **Given** a transfer owned by a Radarr or Sonarr item, stalled for longer than the
   give-up time, **When** the policy check runs, **Then** the transfer is cancelled on the
   provider, the arr item is failed with a reason naming the stall and how long, and the
   arr is asked to blocklist the release.
2. **Given** the same transfer, **When** it gains bytes before the give-up time, **Then**
   nothing is cancelled or failed, and the stall clock clears.
3. **Given** an arr category whose policy is set to **Notify only**, **When** the give-up
   time passes, **Then** nothing is cancelled and the item stays as it is, shown as
   "stalled, past give-up, waiting for you".

---

### User Story 2 - The stall clock survives a restart (Priority: P1)

The daemon restarts every Monday for the backup. Today that resets every stall to zero, so
a transfer stuck for weeks never reaches any limit. With this feature, when a transfer
first stalls, putio-sync records it. After a restart the age carries on from that record.

**Why this priority**: without it no give-up time longer than a few days can ever be
reached on an install that restarts weekly, so User Stories 1 and 3 would never fire.

**Independent Test**: start the daemon against a stand-in provider with a frozen transfer,
let it stall, stop the daemon, start it again, and check the stall's start time and age
are unchanged.

**Acceptance Scenarios**:

1. **Given** a transfer stalled for 5 days, **When** the daemon restarts, **Then** the
   Transfers page still says "stalled 5 d" with the same reason.
2. **Given** a recorded stall, **When** the transfer is found to have gained bytes, has
   finished, or is no longer listed by the provider, **Then** its record is cleared.
3. **Given** the provider could not be reached and the transfer list shown is the last one
   it gave (071), **When** the policy check runs, **Then** that stale list neither starts,
   extends nor clears any stall, and no action runs.

---

### User Story 3 - Choose what happens to other stalled transfers (Priority: P2)

For transfers that are not Radarr/Sonarr grabs (added by hand on Put.io, from a watch
folder, or from the web UI), the user picks one action, run when the give-up time passes:

- **Notify only** (default): nothing is touched; the transfer is shown as past give-up and
  a notification is sent once.
- **Re-add**: cancel the transfer and add it again from its magnet or hash, at most a set
  number of times (default 1). If it stalls again after the last re-add, it falls back to
  Notify only.
- **Cancel**: cancel the transfer on the provider.

**Why this priority**: valuable, but these transfers have a person behind them who may
prefer to decide, so the safe default is to tell them rather than act.

**Independent Test**: set the action to Re-add with one re-add allowed, freeze a transfer
past give-up, check it is cancelled and added again once, freeze the new one, and check it
is only reported the second time.

**Acceptance Scenarios**:

1. **Given** the action is Re-add and a stalled transfer has a magnet link, **When** the
   give-up time passes, **Then** it is cancelled and added again, the new transfer keeps
   the original's destination folder, and the re-add count is recorded against it.
2. **Given** the action is Re-add and the transfer has no magnet or hash to add it again
   from, **When** the give-up time passes, **Then** nothing is cancelled and the transfer
   is reported as "could not re-add: no magnet", as with Notify only.
3. **Given** the action is Cancel, **When** the give-up time passes, **Then** the transfer
   is cancelled and nothing on the local disk is touched.
4. **Given** a provider that cannot do the chosen action, **When** the give-up time
   passes, **Then** it falls back to Notify only, and Settings says beforehand which
   actions each provider supports.

---

### User Story 4 - See why, and keep waiting if I want (Priority: P2)

On Status, Active and Transfers, a stalled transfer says how long it has been stalled, why,
and what will happen next and when: "Stalled 3 d · availability 0% · will re-add in 4 d".
After an action it says what was done. A **Keep waiting** button exempts one transfer from
the policy (it stays badged as stalled), and the Doctor's transfers check names each
stalled transfer and its planned action instead of only counting them.

**Why this priority**: the project's rule since 066 and 073 is to say why something is
waiting. It also lets the user overrule the policy for one rare torrent they want to keep.

**Independent Test**: with a stalled transfer, check the three pages show the age, reason
and next action; press Keep waiting; move past give-up; check no action runs and the page
says "Keep waiting (you chose this)".

**Acceptance Scenarios**:

1. **Given** a transfer stalled 3 days with a give-up time of 7 days and action Re-add,
   **When** the user opens Status, Active or Transfers, **Then** it reads "stalled 3 d,
   will re-add in 4 d" (or the equivalent in the UI language).
2. **Given** the user pressed Keep waiting on a transfer, **When** the give-up time passes
   or the daemon restarts, **Then** no action runs on it; the exemption ends when the
   transfer finishes or disappears.
3. **Given** two stalled transfers, **When** the Doctor runs, **Then** its transfers check
   lists both by name with their age, reason and planned action.

---

### User Story 5 - Quiet, countable logs, events and metrics (Priority: P3)

The log says "Transfer stalled" once when a transfer stalls and once when an action runs,
not on every sweep. Hooks and plugins receive `transfer.given_up` with the action taken.
`/metrics` counts actions taken by kind.

**Why this priority**: it fixes the log noise seen on the NAS and lets people automate or
alert on it, but the feature works without it.

**Independent Test**: freeze a transfer through 10 checks past the threshold and give-up,
and check the log has exactly one stall line and one action line, one `transfer.given_up`
event is sent, and the action counter rises by one.

**Acceptance Scenarios**:

1. **Given** a transfer that stays stalled for 20 checks, **When** the log is read,
   **Then** it holds one "Transfer stalled" line for it (until it moves and stalls again).
2. **Given** an action runs, **When** hooks and plugins are listening, **Then** they get
   one `transfer.given_up` event with the transfer, the provider, the reason, the stall age
   and the action (`arr_failed`, `readded`, `cancelled`, `notified`).
3. **Given** actions have run, **When** `/metrics` is scraped, **Then** a counter of
   actions by kind shows them, with no transfer names or ids as labels.

---

### User Story 6 - Preview the policy before turning it on (Priority: P3)

In Settings › Transfers, under the policy controls, a list shows the transfers stalled
right now and what the current (unsaved) settings would do to each and when.

**Why this priority**: it makes a destructive setting safe to try, but the feature works
without it.

**Independent Test**: with two stalled transfers, change the action in Settings without
saving, and check the preview list updates to show each transfer's planned action and time,
and that nothing is acted on.

**Acceptance Scenarios**:

1. **Given** two stalled transfers, **When** the user changes the action to Cancel and the
   give-up time to 1 day without saving, **Then** the preview shows which would be
   cancelled now and which later, and no transfer is touched.

### Edge Cases

- A transfer recovers on its own after the give-up action was planned but before it ran:
  no action runs and the record clears.
- The provider is unreachable when an action is due, or the action's call fails with a
  network error: the action waits for the next check with a fresh list; it is not counted
  as failed. Only a definite refusal from the provider counts as failed.
- The cancel succeeds but adding again fails (Re-add): the transfer is reported "cancelled,
  could not add again" with the magnet to add by hand (as 071's Real-Debrid retry does), and
  a notification is sent.
- An arr item's arr is unreachable when the item should be failed: the transfer is still
  cancelled and the item marked failed locally; the blocklist call is retried by the
  existing blocklist pass.
- The user changes the give-up time to a shorter value: transfers already past the new
  value are acted on at the next check, not all at once on save. If more than a handful
  would be acted on, Settings warns before saving.
- A transfer listed by Real-Debrid that putio-sync did not add (`existing = "ignore"`) is
  never seen, so never acted on.
- A transfer that finished on the provider but whose files are not downloaded yet is not
  stalled and is never touched by this policy.
- Re-adding a transfer the provider still holds (cancel not yet applied): the re-add waits
  until the old one is gone, as 007's re-add does.
- The policy is turned off (or the give-up time is cleared): only detection runs, as in
  007.

## Requirements *(mandatory)*

### Functional Requirements

**Stall record**

- **FR-001**: The system MUST record, for each stalled transfer, when it last gained
  bytes, its reason, any re-adds done, and whether the user chose Keep waiting, and MUST
  keep that record across restarts.
- **FR-002**: The record MUST be cleared when the transfer gains bytes, finishes, is
  cancelled, or is no longer listed by its provider on a fresh list.
- **FR-003**: A transfer list the provider did not freshly return (the last list kept
  during an outage) MUST NOT start, extend, clear or act on any stall.

**Policy**

- **FR-004**: Users MUST be able to set a give-up time in days (default 7; 0 turns the
  policy off, otherwise 1–365), counted from when the transfer last gained bytes, after
  which the policy action runs.
- **FR-005**: For transfers owned by a Radarr or Sonarr item, the default action MUST be
  to cancel the transfer, mark the item failed with a reason naming the stall, and ask the
  arr to blocklist the release, using the existing failed-item path. Users MUST be able to
  set this per arr category to Notify only instead.
- **FR-006**: For other transfers, users MUST be able to choose one action: Notify only
  (default), Re-add (with a maximum count, default 1), or Cancel.
- **FR-007**: After the maximum number of re-adds, a transfer that stalls again MUST get
  Notify only.
- **FR-008**: The system MUST NOT delete or change any local file as part of this policy;
  it acts only on the provider's transfer and the arr item.
- **FR-009**: When a provider cannot perform the chosen action, the system MUST fall back
  to Notify only for that transfer, and Settings MUST show which actions each provider in
  use supports.
- **FR-010**: Users MUST be able to exempt one transfer with Keep waiting from the web
  UI, the API and the CLI; the exemption MUST persist across restarts and end when the
  transfer finishes or disappears.
- **FR-011**: Policy settings MUST apply without a restart, and at most one action per
  transfer MUST run per check.

**Saying why**

- **FR-012**: Status, Active and Transfers MUST show, for each stalled transfer, its age,
  reason, the next action and when it will run, or the action already taken.
- **FR-013**: The Doctor's transfers check MUST name each stalled transfer with its age,
  reason and planned action.
- **FR-014**: Settings MUST preview, for the transfers stalled now, what unsaved policy
  settings would do and when, without acting.
- **FR-015**: Notify only MUST send one notification per transfer when the give-up time
  passes, through the existing notification channels.

**Logs, events, metrics**

- **FR-016**: The log MUST say "Transfer stalled" once per stall and "Stalled transfer
  given up" once per action, with structured fields (provider, transfer, reason, age,
  action), not on every check.
- **FR-017**: The system MUST send a `transfer.given_up` event to hooks and plugins for
  each action, with the transfer, provider, reason, age and action taken; it MUST be
  documented in EVENTS.md.
- **FR-018**: `/metrics` MUST count actions by kind, with no transfer names or ids as
  labels.
- **FR-019**: New settings MUST be documented in `config.example.toml` and the generated
  config reference, and the change MUST add a CHANGELOG line.

### Key Entities

- **Stall record**: one per stalled transfer: provider, transfer id, when it last gained
  bytes, reason, re-adds done, Keep waiting flag, and the action taken (if any) with its
  time.
- **Stall policy**: give-up time, on/off, the action for non-arr transfers, the maximum
  re-adds, and per arr category whether to hand back to the arr or notify only.
- **Given-up event**: the transfer, provider, reason, stall age and action, sent to hooks,
  plugins and notifications.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: With the policy on, no transfer stays stalled longer than the give-up time
  plus one check interval unless the user chose Keep waiting or the action is Notify only.
- **SC-002**: A stall's age is the same before and after a daemon restart (within one
  check interval).
- **SC-003**: A Radarr or Sonarr grab that stalls past the give-up time is handed back, and
  the arr receives the blocklist request, within one check interval.
- **SC-004**: A transfer that stays stalled produces at most two log lines (stall and
  action) per stall, down from one per check (about 144 a day at the default interval).
- **SC-005**: A user can tell from the Status page alone, without the Doctor or logs, how
  long a transfer has been stalled and what will happen to it next.
- **SC-006**: No local file is ever deleted or changed by this policy (verified by tests
  for every action).

## Assumptions

- The 007 detection (threshold, check interval, reasons) stays as it is; this feature adds
  the record, the policy and the reporting on top.
- "Per category" means the arr categories that already exist (`[arr.categories.<name>]`).
  Transfers not owned by an arr item share one global action, which keeps the settings
  small (Principle VII). Per-folder or per-rule actions can come later if asked for.
- Default give-up time is 7 days: long enough for a rare torrent that wakes up after a few
  days, short enough that an arr grab does not sit for weeks. Default action for non-arr
  transfers is Notify only, so turning the feature on never deletes anything by surprise.
- Re-add rarely helps a transfer stalled by availability below 100% (the swarm is the
  same), so Settings says so next to the Re-add choice; it helps more for "no peers" and
  "no progress".
- Policy actions apply to every transfer the provider lists for this install, including
  ones added by hand on Put.io, because 007's detection already covers them.
- Real-Debrid stays experimental (071). Its cancel and re-add paths exist, but have not been
  run against a real account.
- Out of scope: recovering data from an unfinished transfer, handing a torrent to a local
  torrent client, and finding a magnet's file list from peers.
