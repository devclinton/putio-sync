# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

putio-sync is a Rust CLI, long-running daemon, REST API and web UI that syncs files and torrents
from put.io (Real-Debrid support is experimental). It typically runs unattended on a NAS.

Read `.specify/memory/constitution.md` before planning a change: its principles are binding.
The one that matters most: the tool deletes remote files after syncing, so a false "download
complete" loses data.

## Commands

```bash
cargo build --workspace
cargo test --workspace --no-fail-fast
cargo clippy --workspace -- -D warnings
cargo fmt --check

cargo test -p putio-sync-download --lib stream::        # one module
cargo test -p putio-sync-api --test auth                # one integration test file
cargo test -p putio-sync-db test_name -- --nocapture    # one test

cargo run -p putio-sync-cli -- --help                   # the binary is named `putio-sync`
make ci                                                 # the merge gate (scripts/ci-local.sh)
```

`make ci` is stricter than the four commands at the top. It adds `--all-targets --all-features`,
`cargo audit`, changelog/Dockerfile/Grafana checks, a release build, and clippy plus tests of the
CLI and doctor crates with reduced feature sets (the "lite" CLI). It uses `cargo nextest` when
installed, otherwise `cargo test`.

Some checked-in files are generated, and tests fail when they are stale:

```bash
make config-reference   # docs page, after changing config structs
make i18n-cli           # CLI message catalogs, after changing CLI strings
```

## Architecture

23 crates, `putio-sync-*`. The core ones:

| Crate | Responsibility |
|---|---|
| `client` | put.io HTTP client, and the `Provider` trait that cloud accounts implement |
| `db` | SQLite through sqlx; repositories and migrations |
| `core` | shared config, event bus, filters, rules, logging, redaction |
| `download` | streaming, resume, verification, queue workers, download gates |
| `file-manager` | watch folders and torrent upload |
| `daemon` | schedules sync, watching and downloads |
| `api` | axum REST API, plus the web UI as plain JS in `putio-sync-api/ui` |
| `cli` | argument parsing and wiring; features `server`, `hooks`, `plugins` |

Features have their own crates: `arr` (Radarr/Sonarr), `pipeline`, `precheck`, `subtitles`,
`translation`, `dlna`, `storage`, `doctor`, `plugins`, `hooks`, `notify`, `archive`, `update`,
`tailscale` and `telemetry` (Prometheus metrics).

- New behavior goes in the crate that owns the concern, not in `cli` or `api` glue. Lower crates
  never depend on `daemon`, `api` or `cli`.
- Remote ids are `RemoteId`, not integers: put.io ids are numbers, Real-Debrid ids are text with an
  `rd:` prefix. Use the `Provider` trait unless a feature exists only on put.io.
- Migrations live in `Database::migrate` in `putio-sync-db/src/lib.rs` and run on every open. There
  is no schema version, so each step must be safe to repeat and work on old databases. Two
  processes can open the same old database at once: add columns with `add_column_if_missing`,
  which tolerates the other process winning the race, never with a bare `ALTER TABLE`.

## Conventions

- Work is specified in `specs/NNN-<slug>/` and queued in `ROADMAP.md`. Check both, and the open PRs,
  before starting something: it may be in progress.
- `feat:` and `fix:` commits need a line under **Unreleased** in `CHANGELOG.md`, or
  `[skip changelog]` in the commit message.
- Bug fixes start with a failing test. Tests never contact put.io: use a local mock server, or
  `putio_sync_client::testing::FakeProvider` (feature `testing`).
- New settings go in `config.example.toml`, hot reload without dropping active downloads, and keep
  tokens out of logs, errors and API responses.
- A new crate must be added to `Dockerfile` in three places; `scripts/check-dockerfile-members.sh`
  checks this.

## Known pitfalls

- `rust-toolchain.toml` pins Rust, but only rustup's `cargo` obeys it. If `which cargo` shows
  Homebrew's, run `export PATH="$HOME/.cargo/bin:$PATH"` first, or lints will differ from CI.
- `Tasks/` is mostly historical. Where it disagrees with the constitution or `specs/`, it is wrong.
- Many tests assert a wall-clock upper bound and fail when the machine is busy (several parallel
  builds, a load average far above the core count). Rerun a failing timing test alone before
  treating it as a regression.
- A debug build of the workspace takes about 10 GB. Don't point `CARGO_TARGET_DIR` at a small or
  temporary disk, and delete extra target folders when you're done.
