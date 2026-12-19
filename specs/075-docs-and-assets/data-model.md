# Data model: 075

## Audit finding (audit.md, one table row each)

| Field | Rule |
|-------|------|
| topic | one of: install, config, hot-reload, providers, dlna, troubleshooting, other |
| file, section | path and heading, must exist |
| kind | stale, missing, duplicated |
| evidence | a CHANGELOG entry, config key, command output or store status |
| fix | one line; names the owning page for duplicated items |

The audit ends with a **structure table**: topic, owning page, pages that link to it, what README keeps.

## Shot (site/tools/shots.json, one entry per page)

| Field | Rule |
|-------|------|
| page | unique slug: `status`, `active`, `transfers`, `putio`, `stats`, `settings`, `doctor`, `setup-language`, `setup-profile` |
| route | hash route (`#/doctor`) or path (`/setup#code=…`) |
| mode | `app` (normal mock_ui) or `setup` (`MOCK_SETUP=1`) |
| ready | CSS selector or text that must be visible before capture |
| state | one line: what the shot shows ("Doctor with 8 findings, storage at 93%") |
| mask | optional selectors to mask; empty unless a live value remains (R1) |
| used_by | list of docs pages and channel names |

Each page is captured at `desktop` (1280x800) and `phone` (390x844), `light` and `dark`.

## Screenshot manifest (site/screenshots/manifest.json, generated)

```json
{
  "instant": "2026-06-01T12:00:00Z",
  "made_with": { "macos": "…", "playwright": "1.65.2", "cwebp": "…" },
  "shots": [
    { "file": "doctor-desktop-dark.png", "webp": "doctor-desktop-dark.webp",
      "page": "doctor", "size": "desktop", "theme": "dark",
      "state": "…", "used_by": ["guides/troubleshooting.md", "umbrel"] }
  ]
}
```

Sorted by file name; no timestamps of the run, so it only changes when shots change.

## Listing source (packaging/listing.toml)

| Key | Used by |
|-----|---------|
| `name`, `title` | all |
| `summary` (max 78 chars, Snap limit) | Snap, Homebrew `desc`, Debian first line, winget ShortDescription, Umbrel/CasaOS tagline, site meta |
| `description` (plain paragraphs) | Snap, Debian, Unraid Overview, Umbrel, CasaOS, TrueNAS, winget, Docker label (cut to 512) |
| `unofficial_note` | appended to every store description; check fails if missing |
| `keywords` | winget Tags, TrueNAS keywords |
| `links.homepage`, `links.source`, `links.issues`, `links.docs`, `links.changelog` | all that have link fields |
| `icon` (repo path) | Unraid, CasaOS (raw URL built from it) |
| `screenshots.<channel>` | list of manifest file names (CasaOS screenshot_link) |
| `translations.<lang>.summary/description` | Snap's extra-language paragraphs |
| `container.home_server_paths.<channel>` | per-store sentence (CasaOS `/DATA/Downloads`, Unraid "the array") |

Not in the source: version (Cargo.toml `[workspace.package]`), changelog excerpt (CHANGELOG.md section), digests and checksums (release only, kept as found).

## Channel

| Field | Values |
|-------|--------|
| name | github_release, snap, homebrew, site, docker, debian, unraid, umbrel, casaos, truenas, winget, flathub |
| files | the paths it may write |
| owned keys | per file, the keys it rewrites; everything else is left byte-for-byte |
| status | active, on-hold (winget, flathub, and store submission for the 4 home-server listings) |
| mode | write (in-tree), dry-run (`target/channels/<name>/`), report (prints only) |
