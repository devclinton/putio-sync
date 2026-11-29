## Using putio-sync

### First run

Start the daemon (`putio-sync daemon`, the Docker image or the snap service)
before anything is configured and it waits in setup mode instead of exiting. It
prints a one-time setup code; open `http://<host>:15432/`, enter the code, and
the setup wizard walks through:

1. Connecting Put.io (the device link at put.io/link, or a pasted token).
2. The download folder, checked for write access and free space.
3. What to download, with the presets and top-level folder rules.
4. Optional extras: a watch folder, metrics, Radarr/Sonarr.
5. A dry run showing what the first sync would download.

Finishing writes the config once, creates an API token for the web UI (shown
once) and starts syncing. An API token that is already configured also unlocks
the wizard.

On a headless machine, run the same steps in a terminal:

```bash
putio-sync setup
# or without prompts:
PUTIO_SYNC_PUTIO_TOKEN=... putio-sync setup --download-dir /srv/putio --preset video --yes
```

A daemon in setup mode notices the new config within seconds. Exit codes: 0
written, 1 error, 2 cancelled.

#### Linking with a code (Put.io app ID)

The wizard and `putio-sync setup` can link to Put.io with a code you enter at
put.io/link instead of a pasted token, but only when they know a Put.io app ID.
Releases don't carry one yet, so until you set one both say the device link is
off and ask for a token (from put.io → Settings → API). To turn it on:

1. Sign in at put.io, open **API** from the account menu
   ([app.put.io/oauth](https://app.put.io/oauth)) and choose **Create App**.
   Any name, website and callback URL will do; the device link doesn't use
   the callback.
2. Enter the app's ID (a number) in the web wizard's **Connect Put.io** step
   or in **Settings › Put.io › Put.io**; either turns the device link on at once,
   without a restart. It is saved as `[putio] app_id`, so you can also put it
   in the config yourself. `PUTIO_SYNC_APP_ID` overrides the config, and
   Settings then shows the field as set by environment. A build can carry
   one with `PUTIO_SYNC_BUILTIN_APP_ID=<id> cargo build --release`, used
   when neither is set.

`putio-sync login` uses the same kind of app, with its ID, secret and callback
URL in `PUTIO_CLIENT_ID`, `PUTIO_CLIENT_SECRET` and `PUTIO_REDIRECT_URI`.

### Authentication

To authenticate with Put.io without the wizard:

```bash
putio-sync login
```

This will open your browser for OAuth authentication and save your token to `~/.putiosync/config.toml`.

Alternatively, you can manually set your token in the config file:

```bash
cp config.example.toml ~/.putiosync/config.toml
# Edit ~/.putiosync/config.toml and add your OAuth token
```

### Basic Usage

```bash
# List files in root folder
putio-sync files list

# List files in a specific folder (by path or by ID)
putio-sync files list Movies
putio-sync files list --id 123456

# Download all files
putio-sync download --all

# Download specific files
putio-sync download 123456 789012

# Download with filtering
putio-sync download --all --filter "*.mkv"

# Download with 4 workers and skip existing
putio-sync download --all --workers 4 --skip-existing

# Add torrent from magnet link
putio-sync transfers add "magnet:?xt=urn:btih:..."

# Add torrent from file
putio-sync transfers add movie.torrent

# Watch directory for torrents
putio-sync transfers add --watch ~/Downloads/torrents

# View statistics
putio-sync stat

# View download history
putio-sync history --limit 20

# Delete files
putio-sync files delete 123456 --yes
```
