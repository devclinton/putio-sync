# Contract: channel scripts

## Commands

| Command | Does |
|---------|------|
| `python3 scripts/channels/run.py <channel> [--version X.Y.Z]` | Rewrites that channel's owned keys, then prints `git diff` for its files (or the dry-run output) |
| `python3 scripts/channels/run.py <channel> --check` | Writes nothing; exit 1 and a diff if the files are out of date |
| `make channels` / `make channels-check` | All channels, in the order of the table below |
| `make channels-test` | Unit tests with fixtures (part of `make ci`) |

`--version` defaults to Cargo.toml's workspace version; a leading `v` is accepted.

## Per channel

| Channel | Mode | Files | Owned keys |
|---------|------|-------|------------|
| github_release | write to `target/channels/release-notes-<ver>.md`, print it | | CHANGELOG section for the version; fails if missing |
| snap | write | `snap/snapcraft.yaml` | `title`, `summary`, `description`, `version`, `website` |
| homebrew | write | `packaging/homebrew/putio-sync.rb`, `packaging/homebrew/tap-repository/Formula/putio-sync.rb` | `desc`, `homepage`, `version`; `url` tag; `sha256` kept |
| site | write | `site/index.html` | `<title>`, `<meta name="description">`; warns when landing translations need a refresh |
| docker | write | `.github/workflows/docker.yml`, `docker-dhi.yml` (metadata labels), `packaging/docker/README.md` | `org.opencontainers.image.title/description/url/source/documentation/licenses/vendor` |
| debian | write | `packaging/debian/DEBIAN/control` | `Description`, `Homepage`, `Version` |
| unraid | write | `packaging/unraid/putio-sync.xml` | `Overview`, `Project`, `Support`, `ReadMe`, `Icon`; prints the reminder to copy to devclinton/unraid-templates |
| umbrel | write | `packaging/umbrel/putio-sync/umbrel-app.yml`, `docker-compose.yml` | `tagline`, `description`, `version`, `releaseNotes`, links; image tag; digest kept or `REPLACE_WITH_RELEASE_DIGEST` |
| casaos | write | `packaging/casaos/putio-sync/docker-compose.yml` | `x-casaos` title/tagline/description/icon/screenshot_link, `version`, image tag |
| truenas | write | `packaging/truenas/putio-sync/app.yaml`, `item.yaml`, `ix_values.yaml` | `description`, `app_version`, `keywords`, links; image tag; digest kept (prints that a new one is needed); `version` (chart) and `screenshots` untouched |
| winget | dry-run to `target/channels/winget/` | copies of `packaging/winget/manifests/*` | `ShortDescription`, `Description`, `Tags`, links, `PackageVersion`; installer URLs and hashes kept |
| flathub | report | none | prints the fields a metainfo file would take; writes nothing (see plan, Deviations) |

## Rules

- No network calls at all; no `git commit`, `push`, `tag`, `gh`.
- A file is written only if its content changes; "no change" exits 0.
- Unknown channel, missing listing key, missing CHANGELOG section or a screenshot not in the manifest: exit 2 with one message.
- On-hold channels print `on hold: <reason>` first.
