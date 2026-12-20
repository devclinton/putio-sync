# Installation

Pick your platform, follow its guide, then check the install. Each guide goes from nothing
installed to your first synced files.

## Which install to pick

| Platform | Guide | Status |
|----------|-------|--------|
| Docker, Compose, Synology, QNAP, Portainer, Dockge | [Docker and Compose](site/book/src/guides/docker.md) | Live: `ghcr.io/devclinton/putio-sync` |
| Unraid | [Unraid](site/book/src/guides/unraid.md) | Not in Community Applications yet; add the template by URL |
| TrueNAS SCALE | [TrueNAS SCALE](site/book/src/guides/truenas.md) | Not in the catalog yet; install as a Custom App |
| Umbrel, CasaOS, ZimaOS | [Docker and Compose](site/book/src/guides/docker.md) | Not in the app stores yet; install as a custom app |
| Runtipi | [Docker and Compose](site/book/src/guides/docker.md) | Install as a custom app from the [compose.yaml](packaging/docker-compose/compose.yaml) |
| Raspberry Pi | [Raspberry Pi](site/book/src/guides/raspberry-pi.md) | Live |
| macOS | [macOS](site/book/src/guides/macos.md) | Live: `.pkg` installer, plain tarball, Homebrew tap |
| Windows | [Windows](site/book/src/guides/windows.md) | Live: installer and zip. winget: submitted, in review, not available yet |
| Linux, any distribution | [Linux](site/book/src/guides/linux.md) | Live: standalone binary, Snap (stable), `.deb` |
| Flatpak | | Not on Flathub |
| From source | [below](#from-source) | `cargo install --path putio-sync-cli` |

Homebrew builds putio-sync from source on your Mac, so `brew install` takes a few minutes.
The `.pkg` installer is faster and starts putio-sync at login.

On first run, open `http://<host>:15432/` and enter the setup code from the log. The wizard
connects your account and picks the download folder. You can link Real-Debrid instead of
Put.io (experimental): see [Real-Debrid](site/book/src/real-debrid.md).

---

## From source

Needs Rust 1.96 (pinned in `rust-toolchain.toml`), `pkg-config` and `libssl-dev`
(Debian/Ubuntu) or `openssl-devel` (Fedora).

```bash
git clone https://github.com/devclinton/putio-sync.git
cd putio-sync
cargo install --path putio-sync-cli
```

For a debug build, run `cargo build`, or `cargo run -- --help` to try it without installing.

---

## CLI-only build (lite)

The CLI-only builds are the same `putio-sync` command without the daemon, the HTTP API
and web UI, the setup wizard, metrics or the archive commands. They keep `login`,
`files`, `download`, `stat`, `history`, `queue`, `transfers`, `status`, `health`,
`debug` and `doctor`, and use the same config file. Use one to manage Put.io from a
terminal or a script without running a server. There are two:

| Edition | Event hooks | Lua/WASM plugins |
|---------|-------------|------------------|
| `putio-sync-lite` | yes | no |
| `putio-sync-lite-plugins` | yes | yes |

Hooks and plugins run on the events a command emits (a download finishing or failing,
low Put.io storage), and the command waits up to two minutes for them before it exits.
With plugins, `download` also applies their filters and rename and folder rules. The
transfer events come from the daemon, so a lite build never sends them. In `doctor`,
both skip the Tailscale check, and `putio-sync-lite` also skips the plugins check.

Each release has these tarballs and zips next to the full one, for each edition
(`lite` or `lite-plugins`): `putio-sync-lite-X.Y.Z-linux-x86_64.tar.gz`,
`-linux-aarch64.tar.gz`, `-macos-arm64.tar.gz`, and
`putio-sync-lite-vX.Y.Z-x86_64-pc-windows-msvc.zip` (and `aarch64-`). The binary
inside is still named `putio-sync`.

```bash
curl -LO https://github.com/devclinton/putio-sync/releases/latest/download/putio-sync-lite-X.Y.Z-linux-x86_64.tar.gz
tar -xzf putio-sync-lite-X.Y.Z-linux-x86_64.tar.gz
sudo install putio-sync-lite-X.Y.Z-linux-x86_64/putio-sync /usr/local/bin/
putio-sync login
```

From source, pick the features (leave them out for a CLI with neither):

```bash
cargo build --release -p putio-sync-cli --no-default-features --features hooks,plugins,i18n
```

`i18n` holds the CLI's translations (about 280 KiB in the binary). Leave it out for an
English-only build: `--lang de` then prints `putio-sync: this build has English only.` and
goes on in English.

---

## Hardened images

The same repository also has images built on
[Docker Hardened Images](https://dhi.io): the static binary on a distroless base with no
shell or package manager. They take the same volumes, ports, user (99:100) and command as
the default image, so switching is a tag change.

| Tag | What's in it |
|-----|--------------|
| `dhi-X.Y.Z`, `dhi` | putio-sync only |
| `dhi-ffmpeg-X.Y.Z`, `dhi-ffmpeg` | plus static `ffmpeg`/`ffprobe`, for subtitle transcription |
| `dev-X.Y.Z`, `dev` | putio-sync on a hardened Alpine with a shell and `apk`, for debugging |
| `dev-ffmpeg-X.Y.Z`, `dev-ffmpeg` | the dev image plus `ffmpeg`/`ffprobe` |

`latest`, `X.Y.Z` and `main` stay the Alpine image with ffmpeg.

---

## Updating

putio-sync looks for a newer release on GitHub about a minute after it starts, then once a
day. The request sends only a User-Agent with the running version. When a newer release is
out, the **What's new** page shows it with its release notes, a link to the release, and
**Check now** and **Dismiss** buttons. The notice also says how this copy was installed and
how that install gets the new version:

| Installed with | How it updates |
|---|---|
| Binary from GitHub Releases (Linux, macOS, Windows) | **Update now** downloads a small patch from the running version when the release has one, or else the full binary. It checks the download against the signed `SHA256SUMS`, replaces the binary and restarts. If transfers are running, it asks first; they resume after the restart. If the new version doesn't start cleanly within 90 seconds, the old binary and its database are put back. |
| macOS `.pkg`, Windows `-setup.exe` | **Update now** downloads the new installer, checks it, and opens it, or tells you where it is. |
| Homebrew | `brew update && brew upgrade putio-sync` |
| winget | Not available yet (submission in review) |
| Snap | `sudo snap refresh putio-sync` |
| Debian/Ubuntu `.deb` | Download and install the new `.deb`. |
| Flatpak | Not on Flathub; a bundle you built yourself is rebuilt and reinstalled. |
| Docker | `docker compose pull && docker compose up -d`, or `docker pull` your image and tag, then recreate the container. |
| Unraid | **Docker** page, **Check for Updates**, then **Apply update**. |
| TrueNAS SCALE custom app | Edit the app and change the image tag, or pull the new image and redeploy. See the [TrueNAS guide](site/book/src/guides/truenas.md). |
| CasaOS, ZimaOS, Umbrel custom app | Pull the new image and recreate the container. |

Package managers and containers keep their own files, so putio-sync never replaces itself
there: the notice shows the command or step with a **Copy** button. If it names the wrong
install, set `PUTIO_SYNC_INSTALL`; `GET /status` reports what it detected as
`install_channel`.

**Install updates automatically** (Settings › General › Updates, `[updates] auto_install`,
off by default) is offered only for a binary from GitHub Releases. With it on, a new release
installs once no transfer is running, checking every minute. A version that was rolled back
is never installed again automatically, though **Update now** can still install it.

To stop checking, turn off **Check for updates** in Settings › General › Updates, or set:

```toml
[updates]
check = false
```

**Older versions:** 0.2.x and earlier don't check for updates. 0.3.0 and 0.4.0 show the
notice but can't install it. Update those by hand once, the way you installed them; after
that, a binary from GitHub Releases updates itself.

---

## Verification

Every release has a `SHA256SUMS` file covering its binaries and installers:

```bash
sha256sum --ignore-missing -c SHA256SUMS     # macOS: shasum -a 256 --ignore-missing -c SHA256SUMS
```

After installation, verify putio-sync is working:

```bash
# Check version
putio-sync --version

# Check help
putio-sync --help

# Authenticate
putio-sync login

# List files
putio-sync files list
```

---

## Troubleshooting

### Command not found

**macOS/Linux**:
```bash
# Check if in PATH
which putio-sync

# Add to PATH (bash)
echo 'export PATH="$HOME/.cargo/bin:$PATH"' >> ~/.bashrc
source ~/.bashrc

# Add to PATH (zsh)
echo 'export PATH="$HOME/.cargo/bin:$PATH"' >> ~/.zshrc
source ~/.zshrc
```

**Windows**:
- Restart terminal/PowerShell after installation
- Check PATH environment variable

### Permission denied (Snap)

```bash
# Connect interfaces
sudo snap connect putio-sync:home
sudo snap connect putio-sync:removable-media
```

### SSL/TLS errors

**Debian/Ubuntu**:
```bash
sudo apt-get install ca-certificates
sudo update-ca-certificates
```

**Fedora/RHEL**:
```bash
sudo yum install ca-certificates
```

### Library not found (Linux)

```bash
# Debian/Ubuntu
sudo apt-get install libssl3

# Fedora
sudo dnf install openssl-libs
```

### Cargo install fails

```bash
# Update Rust
rustup update

# Install build dependencies
# Debian/Ubuntu
sudo apt-get install build-essential pkg-config libssl-dev

# Fedora
sudo dnf install gcc pkg-config openssl-devel

# Arch
sudo pacman -S base-devel openssl
```

### Homebrew installation fails

```bash
# Update Homebrew
brew update

# Reinstall
brew reinstall putio-sync
```

---

## System Requirements

### Minimum

- **OS**: Windows 10 1809+, macOS 10.15+, Linux (kernel 4.4+)
- **RAM**: 256 MB
- **Disk**: 50 MB for installation
- **Network**: Internet connection

### Recommended

- **RAM**: 1 GB (for large downloads)
- **Disk**: 1 GB (for download cache)

---

## Next Steps

After installation:

1. **Set up**: start the daemon and open `http://<host>:15432/` for the setup
   wizard (enter the setup code it prints), or run `putio-sync setup` in a
   terminal. `putio-sync login` still works for the token alone.
2. **Browse files**: `putio-sync files list`
3. **Download**: `putio-sync download`
4. **View help**: `putio-sync --help`
5. **Follow a guide**: the [guides](https://devclinton.github.io/putio-sync/docs/guides/index.html)
   walk through setup on each platform, then adding Radarr, Sonarr and more.

See [Using putio-sync](site/book/src/using.md) for usage examples and [All features](site/book/src/features.md) for what it does.

---

## Support

- **Issues**: https://github.com/devclinton/putio-sync/issues
- **Documentation**: https://github.com/devclinton/putio-sync
- **Discussions**: https://github.com/devclinton/putio-sync/discussions
