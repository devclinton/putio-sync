# 59: A built-in layout for local downloads

## Problem

A download lands where it sat on put.io, under its release name:
`Some.Show.S01E02.1080p.WEB-DL-GRP/Some.Show.S01E02.1080p.WEB-DL-GRP.mkv`. A media
server wants `TV Shows/Some Show/Season 01/Some Show - S01E02.mkv`. Today that takes a
plugin (`tv-folders`, `clean-names`) or Radarr/Sonarr. The Organise feature has the naming,
but only moves files that stay on put.io in stream mode.

## Change (scope chosen by the user: built-in layout only)

- `[download.layout]`: `tv` (false), `tv_folder` ("TV Shows"), `movies` (false),
  `movies_folder` ("Movies"). Off by default, so nothing moves for existing installs.
- When on, a download's local folder and name come from
  `putio_sync_core::organise::plan_target`, the naming Organise already uses, read from
  the file's name and put.io folder. Folders are inside the download folder.
- Applied in `DownloadManager::placed` (`putio-sync-download/src/manager.rs`), the one
  place a local folder and name are chosen:
  - `fixed_path` files (Radarr/Sonarr) are never touched: their import needs the path.
  - A plugin's folder or name wins over the layout, each on its own.
  - A numbered name kept from an earlier attempt (`save_as`) still wins for the name.
  - A file no kind reads keeps its put.io folder and name.
- The path is a pure function of the name, the put.io folder and the settings, so a retry
  or a resume finds the same partial file.
- Hot reload: read with the rest of the download settings on each download.
- Files the pipeline stages (watch-folder downloads) keep their release folder and name.
- Events and the dry run name the folder the file really goes to.
- Not in this change: custom name templates, roots outside the download folder, moving
  files already downloaded, a web UI control.

## Risks

- Turning the layout on or off while a file is partly downloaded leaves the partial at the
  old path and starts again at the new one. Documented; no data is lost on put.io because
  the delete only follows a verified download.
- Two releases of one episode map to one path, and the first one's Put.io copy may be gone.
  A finished file at a path the layout chose is resumed or replaced only when the
  database says it is this download's own; otherwise the new file gets a numbered name.
- Anything that predicts the local path from the put.io path (dry run, verify, the
  pipeline's `locate.rs`, DLNA) must be checked: `downloads.local_path` holds the real
  absolute path, so readers of it are fine.

## Tests (first, failing)

- core: the settings default to off, load from an old config, and refuse a folder with
  `..` or a leading `/`.
- download (`FakeProvider` or the local mock server): an episode and a film land at the
  tidy path; an unreadable name keeps its path; a `fixed_path` file keeps its path; a
  plugin's folder wins; a second attempt lands on the same file; another release of the
  episode, and a file already in the library, are kept and the new file is numbered.

## Success criteria

- [x] The new tests fail before the change (they did not compile; with the guard off, the other-release test fails)
- [x] `cargo build --workspace`, `cargo test --workspace`, `cargo clippy --workspace -- -D warnings`, `cargo fmt --check` pass
- [x] Config reference regenerated; `config.example.toml` and the docs describe the setting
- [x] Independent review, findings handled
- [x] PR CI green

## Review

One blocking finding, fixed: two remote files can map to one tidy path (the same episode in
two qualities). With "resume" the second was appended onto the first's finished file, and
with "overwrite" it replaced it, though the first's Put.io copy may already be deleted. A
finished file at a layout-chosen path is now touched only when the database records it as
this download's own; otherwise the new file is saved beside it with a number.

Also handled:

- Events named the Put.io folder with the local name, a path that exists nowhere. They now
  name the folder the file ends up in (this also corrects plugin-placed files).
- The dry run looks for files where the layout puts them.
- Files the pipeline stages keep their release folder and name, so its steps see the
  release as before.
- Tests for another release, a file already in the library, the dry run, and the settings
  mapping.

Known limits: turning the layout off moves a kept numbered name back to the Put.io folder;
no web UI control; files already downloaded are not moved.
