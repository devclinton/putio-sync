# Contract: screenshot command

## Commands

| Command | Does |
|---------|------|
| `make screenshots` | Captures every shot in the manifest, writes changed images and `site/screenshots/manifest.json` |
| `make screenshots-check` | Captures into a temp folder, writes nothing, exits 1 if any image or the manifest would change |
| `node site/tools/screenshots.mjs [--check] [--only <page>]` | The same, called directly; `--only` limits to one page while working on it (never used for the committed set) |

## Preconditions (checked before anything starts)

- `cwebp` on PATH, else: `cwebp not found: brew install webp`.
- libfaketime found (`brew --prefix libfaketime`), else: `libfaketime not found: brew install libfaketime`.
- `site/tools/node_modules` present, else the make target runs `npm ci` and `npx playwright install chromium`.
- `MOCK_UI` may name a prebuilt `mock_ui`; otherwise `cargo run -p putio-sync-api --example mock_ui`.

## Output

- Folder: `site/screenshots/` (fixed).
- Names: `<page>-<size>-<theme>.<png|webp>`; page in `status, active, transfers, putio, stats, settings, doctor, setup-language, setup-profile`; size in `desktop, phone`; theme in `light, dark`. Existing names are kept.
- `site/screenshots/manifest.json`: see [data-model.md](../data-model.md#screenshot-manifest).
- Stdout ends with one line: `screenshots: <changed> changed, <unchanged> unchanged`.

## Exit codes

| Code | Meaning |
|------|---------|
| 0 | Done (normal run) or nothing would change (`--check`) |
| 1 | `--check` found a change; the changed names are printed |
| 2 | A precondition failed, `mock_ui` did not start, or a page did not reach its ready state; committed files untouched |

## Guarantees

- Only fake data: the mocked Put.io, a seeded temp database, a neutral `/tmp/putio-sync-demo-*` folder. No token or account is read from the environment.
- Fixed instant `2026-06-01T12:00:00Z` for server and browser; viewports 1280x800 and 390x844; device scale 1.
- Images are replaced only when their bytes differ.
