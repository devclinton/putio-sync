# putio-sync

[![CI](https://github.com/devclinton/putio-sync/actions/workflows/ci.yml/badge.svg)](https://github.com/devclinton/putio-sync/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/devclinton/putio-sync)](https://github.com/devclinton/putio-sync/releases/latest)
[![Snap](https://snapcraft.io/putio-sync/badge.svg)](https://snapcraft.io/putio-sync)
[![macOS](https://img.shields.io/badge/macOS-.pkg%20%7C%20Homebrew-black?logo=apple)](https://github.com/devclinton/putio-sync/releases/latest)
[![Windows](https://img.shields.io/badge/Windows-installer-0078D6?logo=windows)](https://github.com/devclinton/putio-sync/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**Website and docs: [devclinton.github.io/putio-sync](https://devclinton.github.io/putio-sync/)**

<!-- ANCHOR: overview -->
**Keep a NAS or server in sync with your [Put.io](https://put.io) account.** putio-sync
downloads finished transfers to local storage, sends torrents and magnet links to
Put.io, and works as a download client for Radarr and Sonarr. Real-Debrid is also
supported (experimental). It is one small Rust
binary with a web UI, built to run unattended on a home server: on a NAS it idles at
about 33 MB of memory.

putio-sync is an independent project and is not affiliated with Put.io.

## Highlights

- **Hands-off downloads.** New transfers land on your disk on their own, with parallel,
  resumable downloads, checksum verification and bandwidth schedules. Downloads wait while
  a NAS share is not mounted, instead of filling the disk underneath it.
- **A web UI for everything.** Setup wizard, status, queue, Put.io browser, transfers,
  history, stats, logs and settings, on desktop or phone, light or dark, in 40 languages.
- **Radarr and Sonarr.** It speaks the Transmission protocol, so the *arr apps send
  releases to Put.io and get them back on local disk, with fake releases rejected first.
- **Watch folders.** Drop `.torrent` and `.magnet` files into a folder and they go to your provider (Put.io by default).
- **Per-folder rules.** Video, audio or ebook presets, blocked file types, skip folders,
  delete from Put.io after download.
- **Keeps Put.io tidy.** Empty-folder cleanup, storage warnings, and a Doctor page that
  finds stalled transfers, duplicates and leftovers, with one-click fixes.
- **Media extras.** An optional DLNA server for TVs and Kodi, subtitles from OpenSubtitles,
  and subtitle translation.
- **Real-Debrid too (experimental).** Download from a Real-Debrid account instead of
  Put.io, or from both at once. Tested against stand-in servers only so far.
- **Observable and scriptable.** Prometheus metrics with a Grafana dashboard, event hooks,
  plugins, and a full CLI.

## Install

| Where | How |
|-------|-----|
| Docker, Compose, NAS | `ghcr.io/devclinton/putio-sync`, see the [Docker guide](site/book/src/guides/docker.md) and its [compose.yaml](packaging/docker-compose/compose.yaml) |
| Unraid | Not in Community Applications yet; add the template by URL ([guide](site/book/src/guides/unraid.md)) |
| TrueNAS SCALE | Not in the catalog yet; install as a Custom App ([guide](site/book/src/guides/truenas.md)) |
| Umbrel, CasaOS, ZimaOS, Runtipi | Not in the app stores yet; install as a custom app from the [compose.yaml](packaging/docker-compose/compose.yaml) |
| Linux | Standalone binary, `sudo snap install putio-sync`, or a `.deb` ([guide](site/book/src/guides/linux.md)); [Raspberry Pi](site/book/src/guides/raspberry-pi.md) |
| macOS | `.pkg` installer or `brew install devclinton/putio-sync/putio-sync` ([guide](site/book/src/guides/macos.md)) |
| Windows | `-setup.exe` installer or zip ([guide](site/book/src/guides/windows.md)); winget is submitted, not available yet |
| From source | `cargo install --path putio-sync-cli` (Rust 1.96, pinned in `rust-toolchain.toml`) |

Downloads are on [Releases](https://github.com/devclinton/putio-sync/releases/latest).

[INSTALLATION.md](INSTALLATION.md) has the details for each, and [how each one
updates](INSTALLATION.md#updating).

## Quick start

With Docker Compose:

```bash
mkdir putio-sync && cd putio-sync
curl -fsSLO https://raw.githubusercontent.com/devclinton/putio-sync/main/packaging/docker-compose/compose.yaml
docker compose up -d
docker compose logs putio-sync   # shows a one-time setup code
```

Open `http://<host>:15432/`, enter the setup code, and the wizard connects Put.io and
picks the download folder. The full manual is on the
[docs site](https://devclinton.github.io/putio-sync/docs/); what changed in each build is in
[CHANGELOG.md](CHANGELOG.md), and planned work is in [ROADMAP.md](ROADMAP.md).

<!-- ANCHOR_END: overview -->
## Documentation

The manual lives on the docs site, one page per topic. Its sources are in
[`site/book/src/`](site/book/src/), so every page can also be read on GitHub. Links into
the old, long README still land here: each entry below keeps its old anchor.

| Topic | Pages |
|-------|-------|
| Start | [Guides](https://devclinton.github.io/putio-sync/docs/guides/index.html) · [Installation](INSTALLATION.md) · <a id="using-putio-sync"></a>[Using putio-sync](https://devclinton.github.io/putio-sync/docs/using.html#using-putio-sync) · <a id="all-features"></a>[All features](https://devclinton.github.io/putio-sync/docs/features.html#all-features) |
| Day to day | <a id="web-ui"></a>[Web UI](https://devclinton.github.io/putio-sync/docs/web-ui.html#web-ui) · <a id="commands"></a>[Commands](https://devclinton.github.io/putio-sync/docs/commands.html#commands) · <a id="docker"></a>[Docker](https://devclinton.github.io/putio-sync/docs/docker.html#docker) · <a id="language"></a>[Language](https://devclinton.github.io/putio-sync/docs/configuration.html#language) |
| Settings | <a id="configuration"></a>[Configuration](https://devclinton.github.io/putio-sync/docs/configuration.html#configuration) · [Config reference](https://devclinton.github.io/putio-sync/docs/config-reference.html) (every setting, generated from the code) · [config.example.toml](config.example.toml) · [Real-Debrid (experimental)](https://devclinton.github.io/putio-sync/docs/real-debrid.html) |
| Integrations | <a id="radarr-and-sonarr"></a>[Radarr and Sonarr](https://devclinton.github.io/putio-sync/docs/radarr-and-sonarr.html#radarr-and-sonarr) · <a id="release-check"></a>[Release check](https://devclinton.github.io/putio-sync/docs/release-check.html#release-check) · <a id="media-server"></a>[Media server](https://devclinton.github.io/putio-sync/docs/media-server.html#media-server) · <a id="subtitles"></a>[Subtitles](https://devclinton.github.io/putio-sync/docs/subtitles.html#subtitles) · <a id="subtitle-translation"></a>[Subtitle translation](https://devclinton.github.io/putio-sync/docs/subtitle-translation.html#subtitle-translation) · <a id="metrics"></a>[Metrics](https://devclinton.github.io/putio-sync/docs/metrics.html#metrics) |
| Access | <a id="sign-in-options"></a>[Sign-in options](https://devclinton.github.io/putio-sync/docs/tailscale.html#sign-in-options) · <a id="tailscale"></a>[Tailscale](https://devclinton.github.io/putio-sync/docs/tailscale.html#tailscale) · <a id="what-leaves-your-machine"></a>[What leaves your machine](https://devclinton.github.io/putio-sync/docs/privacy.html#what-leaves-your-machine) |
| Extending | <a id="processing-pipeline"></a>[Processing pipeline](https://devclinton.github.io/putio-sync/docs/processing-pipeline.html#processing-pipeline) · <a id="event-hooks"></a>[Event hooks](https://devclinton.github.io/putio-sync/docs/event-hooks.html#event-hooks) · [Event reference](EVENTS.md) · <a id="plugins"></a>[Plugins](https://devclinton.github.io/putio-sync/docs/plugins-overview.html#plugins) · [Plugin reference](PLUGINS.md) |
| Reference | <a id="advanced-features"></a>[Advanced features](https://devclinton.github.io/putio-sync/docs/advanced.html#advanced-features) · <a id="running-periodic-sync-and-watch-simultaneously"></a>[Periodic sync and watch together](https://devclinton.github.io/putio-sync/docs/sync-and-watch.html#running-periodic-sync-and-watch-simultaneously) · <a id="file-formats--processing"></a>[File formats and processing](https://devclinton.github.io/putio-sync/docs/file-formats.html#file-formats--processing) · <a id="architecture"></a>[Architecture](https://devclinton.github.io/putio-sync/docs/architecture.html#architecture) |
| Project | <a id="development"></a>[Development](https://devclinton.github.io/putio-sync/docs/development.html#development) · [Changelog](CHANGELOG.md) · [Roadmap](ROADMAP.md) |

Contributing: see [TESTING.md](TESTING.md) and [MAINTAINING.md](MAINTAINING.md).

## License

MIT, see [LICENSE](LICENSE). putio-sync is not affiliated with Put.io.
