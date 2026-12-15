# putio-sync

<!-- Written by `make channels` from packaging/listing.toml; edit that file instead. -->

Sync Put.io to your NAS or server, with a daemon and web UI.

putio-sync downloads finished Put.io transfers to a NAS, server or desktop and keeps them in sync. It sends .torrent and magnet files from a watch folder to Put.io, and works as a download client for Radarr and Sonarr.

A web UI walks you through setup and shows the queue, transfers, history and stats. It is a single native binary written in Rust and very light on resources: on a home NAS the daemon idles at about 33 MB of memory.

## Run it

```sh
docker run -d --name putio-sync -p 15432:15432 \
  -v ./config:/config -v ./downloads:/downloads \
  ghcr.io/devclinton/putio-sync:latest
docker logs putio-sync   # shows a one-time setup code
```

Open http://localhost:15432/, enter the code, and the setup wizard connects Put.io.

## Features

- Background daemon with a web UI (port 15432) in 40 languages that works on desktop and phone, in light or dark mode, with a setup wizard
- Status, download queue, Put.io file browser, transfers, history, stats and logs pages
- Parallel, resumable downloads, each checked against Put.io's checksum, with bandwidth schedules by time of day
- Per-folder rules: video, audio or ebook presets, blocked file types, skip or delete from Put.io after download
- Add magnet links and .torrent files from the web UI, or drop them into a watch folder
- Radarr and Sonarr can use putio-sync as a download client, and fake releases (an .exe posing as a movie) are rejected first; autobrr, cross-seed and phone apps can use its qBittorrent Web API
- Doctor page that finds stalled or failed transfers, duplicates, leftover .torrent files and a full Put.io account, with one-click fixes
- Put.io storage warnings, empty-folder cleanup, and a hold on new downloads when the local disk runs low
- Subtitles from OpenSubtitles
- Prometheus metrics (port 9742) with a ready-made Grafana dashboard

## Links

- Docker guide: https://devclinton.github.io/putio-sync/docs/docker.html
- Docs: https://devclinton.github.io/putio-sync/docs/
- Source: https://github.com/devclinton/putio-sync
- Issues: https://github.com/devclinton/putio-sync/issues
- Changelog: https://github.com/devclinton/putio-sync/blob/main/CHANGELOG.md

putio-sync is unofficial and not affiliated with Put.io.
