## Docker

### Pull from GitHub Container Registry

```bash
docker pull ghcr.io/devclinton/putio-sync:latest
```

### Run it

The step-by-step setup, with a Compose file, is in [Set up with Docker and
Compose](guides/docker.md). The first start prints a one-time setup code in the container
log; open `http://<host>:15432/` and the setup wizard writes the config for you. From a
terminal, `docker exec -it putio-sync putio-sync setup` asks the same questions. Without
Compose, see [Without Compose](guides/docker.md#without-compose).

To build the image yourself, run `docker build -t putio-sync .` in a checkout.

### Volume Mounts

The Docker image uses the following directories:

- `/config` - Configuration directory: `config.toml` and the state database `.putiosync.db`
- `/downloads` - Default download directory
- `/watches` - Directory for watching .torrent and .magnet files (optional)

### Environment Variables

- `RUST_LOG` - Set log level (error, warn, info, debug, trace)
- `PUTIO_SYNC_API_TOKEN` - Token for the web UI and API (required to use them)
- `PUTIO_SYNC_API_LISTEN`, `PUTIO_SYNC_API_BIND` - see [Web UI](web-ui.md#web-ui)
- `PUTIO_SYNC_METRICS_*` - see [Verbosity](metrics.md#verbosity)
- `PUTIO_SYNC_ARR_PASSWORD`, `PUTIO_SYNC_RADARR_API_KEY`, `PUTIO_SYNC_SONARR_API_KEY` - see
  [Radarr and Sonarr](radarr-and-sonarr.md#radarr-and-sonarr)
- `TZ` - Time zone for the daily empty-folder cleanup's `run_at` (UTC if unset)

### Ports

The image exposes 9742 (Prometheus metrics) and 15432 (web UI and API). Publish the ones
you use, for example `-p 15432:15432 -p 9742:9742`, or add the port mappings in the
Unraid template. The UI is embedded in the binary; no extra volume or file is needed.

The image's default command is `putio-sync daemon`, which serves the UI on 15432. Set
`PUTIO_SYNC_API_TOKEN` (for example `openssl rand -hex 24`) to sign in with a token you
choose; on Unraid, put it in the template's `PUTIO_SYNC_API_TOKEN` variable.

### Host networking (media server)

TVs find the media server with multicast, which the default bridge network hides. See
[Play downloads on your TV](guides/media-server.md).

### Example: Download Daemon

Run as a daemon that checks for new files every 5 minutes:

```bash
docker run -d \
  --name putio-sync-daemon \
  --restart unless-stopped \
  -v ~/.putiosync:/config \
  -v ~/Downloads/putio:/downloads \
  -e RUST_LOG=info \
  ghcr.io/devclinton/putio-sync:latest \
  putio-sync download --all --daemon --interval 300
```

### Example: Torrent Watcher

Watch a directory for .torrent and .magnet files and automatically upload them:

```bash
docker run -d \
  --name putio-sync-watcher \
  --restart unless-stopped \
  -v ~/.putiosync:/config \
  -v ~/Downloads/torrents:/watches \
  -e RUST_LOG=info \
  ghcr.io/devclinton/putio-sync:latest \
  putio-sync transfers add --watch /watches --daemon
```

### Docker Compose

[`packaging/docker-compose/compose.yaml`](../../../packaging/docker-compose/compose.yaml) runs the
daemon with the web UI on port 15432. See [Set up with Docker and
Compose](guides/docker.md).
