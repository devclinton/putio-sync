# Docs audit (075, PR 1)

Checked on 2026-12-15 against `main` at 0.6.1. No doc content changes until the structure below is approved.

**Summary**

- **Install**: the steps for each platform are written twice, once in INSTALLATION.md and again, in fuller form, in the guides (about 60 to 70% overlap). Several store listings read as installable, but none is submitted: the TrueNAS guide starts with a catalog search that finds nothing. A few commands are wrong (`cargo install putio-sync-cli`, Docker `image --help`).
- **Config**: `example-config.toml` duplicates `config.example.toml`. Three "Restart to change these" comments in the example contradict the generated reference.
- **Hot reload**: the generated reference is the only complete live-or-restart list, but two hand-written lists (sync-and-watch.md, web-ui.md) repeat it and one has already drifted.
- **Providers**: the Real-Debrid docs are accurate, but its warning and setup are on three pages, and the README intro and features.md still read as Put.io only.
- **DLNA**: the "TV can't find it" guide covers switches and multicast but not UDP 1900 or the firewall. The troubleshooting page has no media-server entry.
- **Troubleshooting**: missing rows for held downloads (073), sign-in failures, Put.io being down, and where the log file is.
- **Other**: commands.md misses 10 top-level commands. ROADMAP lists done work under "Queued". Maintainer docs are linked from the user README.

Kinds: **stale** = says something no longer true, **missing** = a user would look here and find nothing, **duplicated** = the same content in two or more places.

## Findings

### Install per platform

| File | Section | Kind | Evidence | Fix |
|------|---------|------|----------|-----|
| INSTALLATION.md, site/book/src/guides/{macos,windows,linux,docker}.md | Per-platform steps | duplicated | INSTALLATION.md l.24-217 restates about 60 to 70% of the guides; the guides are fuller (service file, setup code) | Guides own the steps; INSTALLATION becomes an index (see structure) |
| README.md | Install table | duplicated | Repeats the INSTALLATION TOC with commands | Keep as a short summary that links to the guides |
| INSTALLATION.md | Docker (l.338-351) | stale | Examples pass `--help` and `server --daemon` as image args; `Dockerfile:207` has a `CMD` and no `ENTRYPOINT`, so args replace the whole command | Prefix `putio-sync`, as docker.md does |
| INSTALLATION.md | Arch, Fedora, From source (l.225, 239, 269) | stale | `cargo install putio-sync-cli`; no workflow or script runs `cargo publish` | Use the release tarball; keep only `cargo install --path putio-sync-cli` |
| INSTALLATION.md | Debian (l.186) | stale | "Debian 10+, Ubuntu 20.04+" has no source in debian.yml or the control file | Drop, or state the glibc the build uses |
| INSTALLATION.md | Homebrew (l.26-37) | missing | The formula builds from source (`depends_on "rust" => :build`) | Say it compiles locally and takes a few minutes |
| INSTALLATION.md | Windows (l.77) | missing | "isn't in winget yet" is right; the submission (`devclinton.putio-sync`) waiting for review is not mentioned | Add "submitted, in review" |
| INSTALLATION.md | Home servers (l.399-402) | stale | Umbrel and CasaOS "install from the app store once listed"; no listing is submitted | Say "custom app for now", link `compose.yaml` |
| INSTALLATION.md, README.md | Install tables | missing | Flatpak appears in no install doc; packaging/flatpak/README.md:7 says it isn't on Flathub | One line: not on Flathub |
| INSTALLATION.md | Updating | missing | No rows for winget, Flatpak or a TrueNAS custom app | Add rows or link the guides |
| README.md | Install table (Unraid, Umbrel, CasaOS) | stale | "Templates and app packages" read as store installs | Say "not in the stores yet; install as a custom app or template URL" |
| site/book/src/guides/truenas.md | 2. Install the app | stale | Step 1 searches Discover Apps; the app isn't listed (STORES.md). Port 30569 and user 568 belong to the unsubmitted app | Lead with Custom App and `compose.yaml` |
| site/book/src/guides/index.md | I'm new (l.20-24) | stale | CasaOS, ZimaOS and Umbrel "install from their app stores" | Say "custom app" |
| site/book/src/docker.md | Running with Docker, Build from source | duplicated | Repeats INSTALLATION Docker and guides/docker.md; l.1-60 is a build and cache section, not install | Move build and cache notes to development docs; link the guide |
| snap/README.md | Install | duplicated | Uses `--edge`; INSTALLATION and the Linux guide use stable | Use stable everywhere; mention edge once |
| packaging/STORES.md | Store table | stale | Says "Ready to submit"; submissions have been on hold since 2026-11-09 | Say "On hold, not submitted" |
| packaging/STORES.md | Before any submission, Umbrel step | stale | Cites `v0.1.1`; TrueNAS `app.yaml` has `app_version: 0.4.0`; current is 0.6.1 | Use `<version>`; PR 3's scripts keep versions current |
| packaging/homebrew/putio-sync.rb, README.md | Formula, tap | stale | `version "0.1.1"`, `sha256 "CHECKSUM_HERE"`; the README says the tap "will eventually be published", but README.md:50 links the live tap | Mark the in-repo formula as a template; say the tap is live |
| packaging/winget/manifests, README.md, AUTOMATION.md, WINDOWS-RELEASES.md | Version, install line | stale | `PackageVersion: 0.2.1`; examples use 0.1.x; AUTOMATION.md:117 and WINDOWS-RELEASES.md:80 give `winget install devclinton.putio-sync` as working | Say "not yet available"; version comes from the release |
| guides/raspberry-pi.md, guides/linux.md, deb, tarball, macOS .pkg, Windows installer names | Download names | no issue | Match debian.yml and release-binaries.yml | None |

### Config reference

| File | Section | Kind | Evidence | Fix |
|------|---------|------|----------|-----|
| example-config.toml | whole file | duplicated | Only `putio-sync-core/tests/docs_toml.rs:29` uses it; every doc and package points at `config.example.toml` | Delete it and drop it from the test |
| config.example.toml | `[metrics]` (l.848) | stale | "Restart to change any of these"; `restart.rs` and the reference mark the metrics keys live | Defer to the reference |
| config.example.toml | `[api]` (l.944) | stale | "Restart to change any of these"; only `enabled`, `url` and `listen` need a restart (`RESTART_ONLY`) | Name the three keys |
| config.example.toml | `[transfers]` (l.875) | stale | "Restart to change these"; `[transfers]` is not in `RESTART_ONLY`. Feature 074 is changing this section, so check again after it merges | Match the reference |
| site/book/src/config-reference.md | `[sync] interval_secs` (l.70) | stale | Shows the Rust constant `MIN_SYNC_INTERVAL_SECS`; sync-and-watch.md:27 says 10 | Fix the field's doc comment, then run `make config-reference` |
| site/book/src/config-reference.md | Other environment variables | missing | `RUST_LOG` is not on the page (0 hits). `PUTIO_SYNC_REAL_DEBRID_URL`, `PUTIO_SYNC_UPDATE_API` and `PUTIO_SYNC_UPDATE_PUBKEY` exist in code but appear in no doc | Add `RUST_LOG`; add the others only if they are meant for users |
| site/book/src/configuration.md | Environment variables (l.324-336), Basic configuration (l.275-297) | duplicated | Repeats the reference's env table, and metrics.md:33-38 repeats more of it | Link to the reference |
| site/book/src/using.md, site/book/src/docker.md | Config setup (using.md:66, docker.md:68) | stale | `cp config.example.toml …` assumes a repo checkout; package users don't have the file | Point to the setup wizard or `putio-sync setup` |
| site/book/src/config-reference.md | sections and keys | no issue | Generated from the config structs; the test fails when it is stale; every example section has a heading | None |

### Hot reload

| File | Section | Kind | Evidence | Fix |
|------|---------|------|----------|-----|
| site/book/src/sync-and-watch.md | Live configuration changes (l.74-83) | stale | Its startup-only list misses `provider`, `providers`, `watch.provider` and `arr.categories` (`restart.rs` `RESTART_ONLY`) | Keep the 2 s reload mechanism and link to the reference for the list |
| site/book/src/web-ui.md | Settings from the UI (l.292-308) | duplicated | A hand-written live-or-restart table repeating the reference's Applies column | Keep only what the UI shows; link to the reference |
| site/book/src/configuration.md | l.316 | duplicated | Repeats real-debrid.md's restart rule | Link |
| site/book/src/config-reference.md | intro (l.8-11) | missing | No mention that under `server` (not `daemon`) listener and watcher changes need a restart; only web-ui.md:309-314 says so | Add one sentence |
| CHANGELOG.md hot-reload entries; config.example.toml per-key remarks; SIGHUP | | no issue | Agree with `restart.rs`; reload is file polling, so there is no SIGHUP to document | None |

### Cloud providers

| File | Section | Kind | Evidence | Fix |
|------|---------|------|----------|-----|
| README.md | Intro (l.13-17) | stale | "in sync with your Put.io account"; Real-Debrid shipped in 0.6.0 and appears only at l.37-38 | Add that Real-Debrid is also supported (experimental) |
| README.md | Watch folders (l.30-33) | stale | Watch folders "go to Put.io"; 0.6.0 sends them to `[watch] provider` | "to your provider (Put.io by default)" |
| site/book/src/features.md | whole list | missing | No Real-Debrid or provider entry | Add one linking real-debrid.md |
| site/book/src/using.md | Wizard (l.10, 31-55) | stale | The wizard is described as linking Put.io only; 0.6.0 added "Link with Real-Debrid" | One sentence and a link |
| INSTALLATION.md | First run | missing | No provider mention | One line linking real-debrid.md |
| site/book/src/real-debrid.md, guides/two-providers.md, configuration.md (l.308-311) | Warning and setup | duplicated | The "experimental" warning and the provider setup are on three pages, worded differently | real-debrid.md owns the reference; two-providers.md keeps the walkthrough |
| site/book/src/media-server.md | Put.io root (l.22-25) | missing | Doesn't say whether the DLNA `putio` root and stream mode work with Real-Debrid | Check the code, then add one line |
| real-debrid.md status, two-providers.md steps, commands.md `--provider` | | no issue | "Experimental, not run against a real account" still matches CHANGELOG 0.6.0 | Keep |

### DLNA and media server

| File | Section | Kind | Evidence | Fix |
|------|---------|------|----------|-----|
| site/book/src/guides/media-server.md | If the TV can't find it (l.37-44) | missing | Covers bridge networking, guest Wi-Fi, switches that drop multicast and IGMP snooping, but not SSDP on UDP 1900 or the host firewall; that is only in INSTALLATION.md:386-388 | Add: allow UDP 1900 and TCP 8200 on the host firewall |
| site/book/src/guides/troubleshooting.md | whole page | missing | No DLNA, TV or multicast entry | Add a "TV can't find the media server" row linking the guide |
| site/book/src/media-server.md, guides/media-server.md, INSTALLATION.md:373-388, guides/docker.md:108 | Host networking | duplicated | The same advice in four places | guides/media-server.md owns it; others link |
| site/book/src/media-server.md | Organise TV and movies (l.40-63) | duplicated | Organise is a separate feature (023, 024) inside the DLNA page | Move to its own page |
| site/book/src/media-server.md settings and limits; CHANGELOG DLNA entries | | no issue | Match CHANGELOG | None |

### Troubleshooting

| File | Section | Kind | Evidence | Fix |
|------|---------|------|----------|-----|
| site/book/src/guides/troubleshooting.md | Common causes (l.38-46) | missing | No row for downloads held by the folder guard (073); documented only in configuration.md:117-149 | Add a row: Use this folder or `putio-sync folder confirm` |
| same | Common causes | missing | Only "token was revoked"; nothing on a first sign-in failing or the device link needing an app ID | Add a row linking using.md |
| same | Common causes | missing | No row for Put.io being down (`putio.unreachable` exists as an event only) | Add a row |
| same | Read the logs | missing | Only the Logs page; the file path `~/.putiosync/logs/putio-sync.log` and `docker logs` are elsewhere | Add the file and container paths |
| site/book/src/commands.md | `doctor` (l.196) | stale | "See [Doctor](#doctor)" links to itself; the checks are at advanced.md#doctor | Fix the link |
| site/book/src/advanced.md | Doctor, Download folder row | stale | Says only "missing or not writable"; the doctor also reports the 073 hold | Add the hold case |
| troubleshooting.md stalled, disk, permissions, doctor rows | | no issue | Match advanced.md and commands.md | None |

### Other

| File | Section | Kind | Evidence | Fix |
|------|---------|------|----------|-----|
| site/book/src/commands.md | whole page | missing | Has no sections for `daemon`, `server`, `status`, `health`, `queue`, `create`, `archive`, `metrics`, `db`, `completions` (`putio-sync-cli/src/cli.rs`) | Add short sections; `debug` marked internal |
| site/book/src/using.md | Basic usage, Authentication | duplicated, stale | Re-lists commands.md examples; suggests `login` and copying the example config while its own First run says the wizard writes the config | Keep first run only; link commands.md |
| PLUGINS.md | l.10 | stale | "four plugins that send notifications"; plugins-overview.md lists seven (adds Plex, Jellyfin, Emby) | Fix the count; plugins-overview.md owns the intro |
| PLUGINS.md vs site/book/src/plugin-workbench.md | authoring | duplicated (to confirm) | Both cover writing plugins; not diffed line by line | PLUGINS.md keeps the manifest and API; the workbench page keeps the workflow |
| EVENTS.md | l.3 | stale (to confirm) | Links `site/book/src/event-hooks.md` as a repo path; may break when the book includes it, unless repolinks.py rewrites it | Check the built site; fix if broken |
| README.md | Docs table, Project row (l.91) | stale | Lists TESTING.md and MAINTAINING.md (maintainer guides) next to user docs | Move to a Contributing line |
| scripts/README.md | Manual release steps (l.90-91) | stale | Edits `putio-sync-cli/CHANGELOG.md`; root CHANGELOG.md is current since October 2026 | Point at CHANGELOG.md |
| ROADMAP.md | "Queued" headings (l.8, l.88) | stale | Most entries under both are marked "(done)"; 071 (l.552) says "Built" without "(done)" | Split into Built and Queued |
| site/book/src/SUMMARY.md | Order (l.5-24 vs l.31) | stale | Guides come before Getting started (Installation, Using) | Put Getting started first |
| specs/ | 022, 028, 055, 058 | stale | Four numbers are used twice (`022-media-server` and `022-stream-mode-dlna`, and so on) | Note only; renaming would break links |
| site/book/src/{events,plugins,installation,changelog}.md | | no issue | One-line includes of the root files, so no copy to drift | None |
| README.md length and scope | | no issue | 95 lines; matches the 065 split goal | None |

## Proposed structure

One owner per topic. Other pages keep at most one sentence and a link.

| Topic | Owning page | Pages that link to it | README keeps |
|-------|-------------|-----------------------|--------------|
| Which install to pick, channel status, lite builds, hardened images, updating, verifying | INSTALLATION.md (book: installation.md), cut to an index and these tables | README, guides/index.md | A 9-row table: platform → guide link, plus the Docker one-liner |
| Install steps per platform | guides/{macos,windows,linux,docker,raspberry-pi,unraid,truenas}.md | INSTALLATION.md index | Nothing beyond the table |
| Store submission steps (maintainer) | packaging/STORES.md, statuses set to on hold | MAINTAINING.md | Nothing |
| Every config key, default, env var, live or restart | config-reference.md (generated) | configuration.md, sync-and-watch.md, web-ui.md, config.example.toml comments | A link |
| Config tasks (how to set up folders, rules, auth) | configuration.md | using.md | Nothing |
| How hot reload works (2 s polling, banner, `/settings/status`, `daemon` vs `server`) | sync-and-watch.md "Live configuration changes" | web-ui.md, config-reference intro | Nothing |
| Real-Debrid reference | real-debrid.md | features.md, using.md, configuration.md, INSTALLATION first run | One intro clause and a feature bullet |
| Two providers walkthrough | guides/two-providers.md | real-debrid.md | Nothing |
| DLNA settings | media-server.md (Organise moves to organise.md) | features.md | Feature bullet |
| TV can't find the server (multicast, host networking, UDP 1900, firewall) | guides/media-server.md "If the TV can't find it" | media-server.md, INSTALLATION, guides/docker.md, troubleshooting.md | Nothing |
| Troubleshooting entry point | guides/troubleshooting.md | Doctor (advanced.md#doctor), held downloads (configuration.md), DLNA guide, logs | A link |
| Doctor checks | advanced.md#doctor | commands.md, troubleshooting.md | Nothing |
| CLI commands | commands.md | using.md | Nothing |
| Plugins | plugins-overview.md (intro), PLUGINS.md (manifest and API), plugin-workbench.md (workflow) | features.md | Feature bullet |
| Events | EVENTS.md (reference), event-hooks.md (how-to) | | Nothing |
| Maintainer docs | MAINTAINING.md, TESTING.md, scripts/README.md (out of the book) | README "Contributing" line | One line |
| Roadmap | ROADMAP.md with Built and Queued sections | | Nothing |

Book order (SUMMARY.md): Introduction, Getting started (Installation, Your first sync, Using, Commands, Configuration, Config reference), Guides, Integrations, Extending, Project.

## Not in this audit

- Translations of the docs site (`site/i18n`) follow the English pages; they are regenerated after the rewrite, not audited.
- `[transfers]` docs may change again with feature 074; recheck after it merges.
- Wording and tone of each page beyond the findings above.
