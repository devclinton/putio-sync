# Research: Docs refresh and repeatable doc assets (075)

## R1. Why screenshots change on every run today

Decision: freeze time in both the server and the browser.

Findings:
- `putio-sync-api/examples/mock_ui.rs` seeds history, stats, transfers and stalls relative to `Utc::now()` / `SystemTime::now()`.
- The API also reads the real clock for windows and ages: `routes/system/stats.rs` (summary and release stats), `routes/releases.rs`, `routes/system/usage_stats.rs`, `handlers/transfers.rs` (stall age), `putio-sync-db/src/releases.rs`.
- The UI formats ages with `Date.now()` (`ui/format.js` `relative()`), and Stats shows day labels, so absolute dates move daily.
- `screenshots.mjs` uses a fixed 600 ms settle wait and no animation control.

Choice:
- **Server**: run `mock_ui` under libfaketime (`brew install libfaketime`) with `FAKETIME="@2026-06-01 12:00:00"` and `DYLD_INSERT_LIBRARIES`. The clock starts at that instant and ticks, so timers still work, and every `Utc::now()` in seed and API code agrees. No production code changes.
- **Browser**: Playwright `page.clock.setFixedTime()` to the same instant plus a fixed offset (60 s), so `relative()` output is stable.
- **Rendering**: screenshots with `animations: "disabled"` and `caret: "hide"`, a wait on a "ready" condition per page instead of a fixed timeout, and `mask` for any value the spike shows is still live (a last resort, listed in the manifest).

Alternatives considered:
- A clock override in production code (`PUTIO_SYNC_NOW`): touches many crates for a docs tool; rejected under Principle VII.
- Seeding relative to real now and freezing only the browser: day labels and "since" windows still move; rejected.
- Running the whole capture in a Linux container with `faketime`: reliable and gives fixed fonts, but needs a Linux build of the example and Chromium image. Kept as the fallback if libfaketime fails on macOS, and as the CI route (R4).

Risk: libfaketime on macOS arm64 is less tested than on Linux. Task T0xx is a spike that proves two runs give identical bytes before the rest of the work starts.

## R2. Setup wizard and Doctor screens

- Doctor: `mock_ui` already wires a `Doctor` with seeded findings (storage at 93%, failed and stalled transfers, duplicate, orphan torrent, stale partial, unknown config key). `#/doctor` needs no new mocks.
- Setup wizard: `mock_ui` serves the normal router, not `setup_router` (feature 013, `putio-sync-api/src/setup.rs`). The wizard is only served while the daemon has no usable config.

Decision: add `MOCK_SETUP=1` to `mock_ui`. It serves `setup_router` with a fixed setup code and the mocked Put.io, and prints `Open http://…/setup#code=…`. The script captures the language step and the usage-profile step (feature 056). The Put.io link step needs the device-code flow; it is not captured.

Alternative: drive the real binary in setup mode. Rejected: it would talk to the real Put.io for the device code.

## R3. Determinism check and image writes

Decision: capture into a temp folder, then copy a file over the committed one only when its bytes differ. Report "N changed, M unchanged". A `--check` flag captures and fails if any file would change, without writing.

PNG from Playwright and WebP from `cwebp` are byte-stable for the same pixels on the same machine and versions. Pinned: Playwright (already pinned in `site/tools/package.json`), Chromium revision (follows Playwright), `cwebp` version printed in the manifest.

Fonts: the UI uses the system font stack, so images differ between machines. The committed images come from the maintainer's Mac; the manifest records the macOS, Playwright and cwebp versions used.

## R4. Running it in CI (document only)

Needs: a Linux runner with the Rust toolchain (or a prebuilt `mock_ui` via `MOCK_UI`), `npx playwright install --with-deps chromium`, `faketime` (`apt install faketime`), `webp`, and a fixed font package (for example `fonts-dejavu` with the UI's stack falling back to it). Images made on Linux differ from Mac images, so CI would either own the committed images or run `--check` only against Linux-made images. About 3 to 5 minutes after a cached build. Not built in this feature.

## R5. Top-level command

Decision: `make screenshots` and `make screenshots-check` in the existing Makefile (the repo uses make, not just). They run `npm ci` in `site/tools` when `node_modules` is missing, check for `cwebp` and libfaketime, then run `node site/tools/screenshots.mjs`.

## R6. Channel metadata today (checked 2026-12-15)

- Five different short descriptions: Snap "Sync Put.io to your NAS or server…", winget "Sync your Put.io account to local storage…", Homebrew and Debian "CLI tool for syncing files from Put.io…" (out of date), Umbrel and CasaOS "Download your Put.io transfers automatically", site "keep a NAS in sync with Put.io".
- Stale versions: Homebrew 0.1.1, winget 0.2.1, TrueNAS app_version 0.4.0; workspace is 0.6.1 (Snap, Debian, Umbrel, CasaOS match).
- Docker: no LABELs in either Dockerfile; `docker.yml` passes only metadata-action defaults.
- Release notes: `release.yml` uses `scripts/changelog-section.sh` (awk over Keep a Changelog sections).
- Flatpak: manifest only, no metainfo file anywhere.
- Release-only values: Homebrew sha256 (filled by `homebrew.yml`), Umbrel and TrueNAS image digests, winget installer hashes (komac fills them at release).
- Site: `site/index.html` meta description and title; landing translations are keyed by a hash of the English text, so a changed English string needs `landing_i18n.py` and a translation pass.

## R7. Script language and source format

Decision: Python 3.11+ stdlib, source in TOML (`tomllib`).

Rationale: Python is already used in `site/tools`, has `tomllib`, `difflib`, `xml` and `unittest` built in, and needs no install step. TOML matches the Rust project's config style and supports multi-line strings for descriptions.

Alternatives: bash (too fragile for YAML/XML edits and tests); Node (would need a YAML package for edits, or the same hand-written editors anyway).

## R8. Editing files without a YAML library

Decision: owned-key editors. Each channel names the exact keys it owns; a helper replaces a top-level or dotted-path YAML scalar or block scalar (`|`/`>`), an XML element's text, a Ruby `desc "…"` string, or an HTML meta attribute. Everything else stays byte-for-byte, so comments and layout survive and the "copy to the store repo" steps in STORES.md stay valid. Each helper has fixture tests, including a "no change, no write" case.

Alternative: render whole files from templates. Rejected: it moves every store file into a template and makes hand edits harder to carry over.
