# Implementation Plan: Docs refresh and repeatable doc assets

**Branch**: `075-docs-and-assets` | **Date**: 2026-12-15 | **Spec**: [spec.md](spec.md)

**Input**: Feature specification from `specs/075-docs-and-assets/spec.md`

## Summary

Four small PRs, in order:

1. **Audit** (PR 1): `specs/075-docs-and-assets/audit.md` lists stale, missing and duplicated docs with evidence, and proposes a structure. No doc content changes. The maintainer approves the structure here.
2. **Rewrite** (PR 1b): applies the approved structure. Its size depends on the audit, so it gets its own PR.
3. **Screenshots** (PR 2): `make screenshots` runs `mock_ui` under a frozen clock (libfaketime for the server, the Playwright clock for the browser), adds the Doctor page and two setup wizard steps, writes images only when bytes change, and writes `site/screenshots/manifest.json`.
4. **Channels** (PR 3): `packaging/listing.toml` is the one source. `scripts/channels/` (Python 3.11+, stdlib only) has one script per channel that rewrites only the keys it owns and prints a diff. `make channels` and `make channels-check` run them all. Nothing pushes or submits.

Each PR adds a line under `[Unreleased]` in CHANGELOG.md.

## Technical Context

**Language/Version**: Node 22 (screenshots, already used by `site/tools`); Python 3.11+ stdlib (channel scripts, for `tomllib`); Rust stable (the `mock_ui` example only); bash/make glue.

**Primary Dependencies**: Playwright 1.65.2 (pinned already); `cwebp` (already required); **new dev tool:** libfaketime (`brew install libfaketime`), used only by the screenshot command. No new crates, npm packages or Python packages.

**Storage**: files in the repo: `site/screenshots/`, `packaging/**`, `snap/snapcraft.yaml`, `site/index.html`, `.github/workflows/docker.yml`. Dry-run output goes to `target/channels/` (already ignored).

**Testing**: Python `unittest` for the channel scripts against fixture copies of each channel file (`scripts/channels/tests/`), run by `make channels-test`, which `make ci` calls. The screenshot command's own test is its determinism check (`make screenshots-check` twice). `cargo test` covers the `mock_ui` example building.

**Target Platform**: macOS (maintainer's Mac) for screenshots; any machine with Python 3.11+ for channel scripts.

**Project Type**: docs and release tooling in a Rust workspace.

**Performance Goals**: the full screenshot set (9 pages x 2 sizes x 2 themes = 36 shots) in under 5 minutes after the first build; channel scripts under 2 s each.

**Constraints**: only fake data; no network writes by any script; Flathub content not AI-written (see Deviations).

**Scale/Scope**: about 10 top-level docs and 34 site pages to audit; 36 screenshots; 11 channels.

## Constitution Check

| Principle | Status |
|-----------|--------|
| I. Crate boundaries | Pass. Only `putio-sync-api/examples/mock_ui.rs` changes (adds `MOCK_SETUP=1`). No production crate changes. |
| II. Local-first verification | Pass. `make screenshots-check` and `make channels-check` run locally; `make ci` gains `channels-test` (no browser needed). Screenshots stay out of `make ci` because they need a browser and a Mac; CI needs are only documented. |
| III. Tests without Put.io | Pass. Screenshots use the mocked Put.io; channel tests use fixtures. |
| IV. Download integrity | Not affected. |
| V. Observable by default | Not affected. |
| VI. Secrets stay secret | Pass. No token is read; the demo token printed by `mock_ui` is a fixed fake. Images are checked for real paths, hosts and IPs (neutral `/tmp/putio-sync-demo-*` folder, as today). |
| VII. Simplicity | Pass with one new dev tool (libfaketime), justified in research R1: the alternative is a clock override across production crates. Python stdlib only; no YAML library, so writers edit only owned keys with small, tested helpers. |

Post-design re-check: still passes.

## Deviations from the brief (for review)

- **Flathub**: the brief asks for dry-run files. Flathub rejects manifests with AI-generated or AI-assisted content, and there is no metainfo file in the repo yet. The Flathub script therefore writes nothing: it prints which `listing.toml` fields a metainfo file would use, for the maintainer to write by hand. Say if you want generated draft files anyway.
- **Debian**: the spec's assumptions skipped it, but its `Description` is an old CLI feature list ("CLI tool for syncing files…"). It gets a script because it is cheap and drifted.
- **Docker "README excerpt"**: ghcr shows the `org.opencontainers.image.description` label (512 characters max) and the linked repo README. The script fills the labels in `docker.yml`'s metadata step and writes `packaging/docker/README.md` (intro, run command, links) for any registry page that takes a README.

## Project Structure

### Documentation (this feature)

```text
specs/075-docs-and-assets/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── screenshots-cli.md
│   └── channels-cli.md
├── audit.md              # PR 1 output
└── tasks.md              # /speckit-tasks
```

### Source code

```text
Makefile                                  # screenshots, screenshots-check, channels, channels-check, channels-test
putio-sync-api/examples/mock_ui.rs        # MOCK_SETUP=1 serves the setup wizard
site/tools/screenshots.mjs                # clock, ready waits, manifest, byte-compare, --check
site/tools/shots.json                     # the shot list: page, route, ready selector, state, used_by
site/screenshots/manifest.json            # generated
packaging/listing.toml                    # one source of listing text
packaging/docker/README.md                # generated
scripts/channels/
├── listing.py                            # load listing.toml, workspace version, changelog excerpt
├── edit.py                               # owned-key editors: YAML scalar/block, XML element, Ruby string, HTML meta
├── run.py                                # `python3 scripts/channels/run.py <channel>|all [--check]`
├── channels/                             # one module per channel
│   ├── github_release.py  snap.py  homebrew.py  site.py  docker.py  debian.py
│   ├── unraid.py  umbrel.py  casaos.py  truenas.py
│   └── winget.py  flathub.py             # dry-run / report only
└── tests/                                # unittest + fixtures
```

**Structure Decision**: the screenshot work stays in `site/tools` next to the existing tool; channel scripts go in `scripts/channels/` with the other release scripts. `release.yml` switches from `scripts/changelog-section.sh` to `run.py github_release` so release notes come from the same path (the shell script stays as a thin wrapper for `pre-release-check.sh`).

## Delivery

| PR | Contents | Done when |
|----|----------|-----------|
| 1 | `audit.md`, CHANGELOG line | Maintainer approves the structure |
| 1b | Doc rewrite per approved structure; INSTALLATION winget line marked pending | Links pass `site/tools/build.sh`, house style |
| 2 | Screenshot tooling, regenerated images, manifest, CI notes in `site/tools/README` section of TESTING.md | Two runs, zero changed files |
| 3 | listing.toml, channel scripts, tests, make targets, first regenerated channel files | `make channels-check` passes; `make ci` passes |

Commits use the project's commit email and times; no AI attribution in commits or PRs. `cargo clean` after each build step in the worktree.

## Complexity Tracking

| Addition | Why needed | Simpler alternative rejected because |
|----------|------------|-------------------------------------|
| libfaketime dev tool | The API reads the real clock in stats, releases and stall ages; seeds alone can't freeze it | A clock override in production crates is a larger change for a docs tool |
| Owned-key text editors instead of a YAML/XML library | Keep files' comments and layout; no new dependency | Full rewrite from templates would move hand-maintained store files into templates and break the "copy to store repo" flow in STORES.md |
