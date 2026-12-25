# 60: The download layout in the web UI

**Status:** done (PR #206). **Type:** `feat:`. **Branch:** `feat/layout-web-ui`

## Problem

`[download.layout]` (plan 59) can only be set by editing the config file. Every other
download setting has a control under Settings, Downloads.

## Change

- **Public API (approved by the user on 2026-12-25):** `GET /settings/download` returns a
  `layout` object (`tv`, `tv_folder`, `movies`, `movies_folder`), and `PUT` accepts it. A
  `PUT` without `layout` leaves the saved layout as it is, so older API clients keep
  working. The config's own check refuses a folder with a leading `/` or a `..`.
- `layout` applies from the next download, like `on_existing`: the save hands the download
  manager the new settings. It is listed with the live fields.
- Settings, Downloads gets a "Tidy folders" card: two switches, two folder names and an
  example of where an episode and a film would land. It saves only `layout`, on top of the
  rest of the group. The fields are in the settings catalog, so search finds them.
- The save preview shows the layout in words, not as JSON.
- No new dependency, no schema change.

## Tests

- `putio-sync-api/tests/settings.rs`: the layout is in the GET body with its defaults, a
  bad folder is refused and nothing changes, a save is kept and reaches the download
  manager, a body without `layout` keeps it, and the preview marks it live.
- `putio-sync-api/tests/settings_assistant.rs` (existing): every field has an "affects" line.
- `putio-sync-api/tests/ui/layout.test.mjs`: the body the card saves, the wording of the
  preview and the examples.
- `settings_sections.test.mjs`: the card is in the Downloads section.

## Success criteria

- [x] The new tests failed before the change
- [x] `cargo fmt --check`, `cargo build --workspace`, clippy (workspace, strict and lite)
      and `cargo test --workspace` pass
- [x] UI catalog regenerated; docs and changelog updated
- [x] The card checked in a browser against a local daemon
- [x] Independent review, findings handled
- [x] PR CI green

## Review

An independent read-only review found one defect and some small points:

- **Fixed:** the examples box had `role="status"`, which the shared form uses to find the
  card's message line, so "Saved" and "Defaults filled in" were written over the examples.
- **Fixed:** the card now says a change applies from the next download, and the docs say
  that a `layout` with only some values sets the others to their defaults.
- **Fixed (found by the full test run):** the card had no help text in `tour_content.js`.
- **Left:** the words of the preview line ("TV in Series", "off") are not in the
  translation catalog, like the other preview descriptions.
- Checked and found fine: no input through the field puts a file outside the download
  folder; a save from another Downloads card keeps the layout; the catalog links open the
  right inputs; hot reload and the save both hand the layout to the download manager.

Browser check against a local server (dummy put.io token): the search link focuses the
first switch, the example and the preview follow the inputs, Save writes
`[download.layout]` and shows the API's message, Defaults resets the editor without saving.
Not checked: a non-English UI, a narrow screen, a real put.io account.
