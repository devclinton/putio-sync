# Quickstart: checking 075

## Audit (PR 1)

1. Open `specs/075-docs-and-assets/audit.md`.
2. Each topic in spec FR-002 has rows or "no issue"; each row has file, section, kind, evidence, fix.
3. The structure table gives each topic one owning page.

## Screenshots (PR 2)

```bash
brew install libfaketime webp
```

```bash
make screenshots
```

```bash
make screenshots-check
```

Expected: the second command prints `0 changed` and exits 0. Then change one CSS colour on the Doctor page, run `make screenshots-check`: it exits 1 and names only `doctor-*` files. Revert.

Spot-check: open `site/screenshots/doctor-desktop-dark.png` and `setup-profile-phone-light.png`; no real user, host, path or IP. `manifest.json` lists 36 shots.

## Channels (PR 3)

```bash
make channels-test
```

```bash
make channels-check
```

Edit `summary` in `packaging/listing.toml`, then:

```bash
python3 scripts/channels/run.py snap
```

Expected: the diff touches only `snap/snapcraft.yaml`. Run `make channels` to update the rest, check the diff, revert if testing.

```bash
python3 scripts/channels/run.py github_release --version 0.6.1
```

Expected: prints the `## [0.6.1]` section of CHANGELOG.md. `python3 scripts/channels/run.py winget` writes only under `target/channels/winget/`; `flathub` writes nothing.

Network check: run `make channels` with networking off; it succeeds.
