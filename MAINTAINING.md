# Maintainer Guide

This guide is for maintainers of the putio-sync project, covering release procedures, package management, and ongoing maintenance tasks.

## Table of Contents

- [Quality Gate](#quality-gate)
- [Release Process](#release-process)
- [Package Management](#package-management)
- [GitHub Secrets](#github-secrets)
- [Monitoring](#monitoring)
- [Troubleshooting CI/CD](#troubleshooting-cicd)
- [Security](#security)
- [Community Management](#community-management)

---

## Quality Gate

`make ci` is the merge gate. It runs `scripts/ci-local.sh`: format check, clippy with
`-D warnings`, all tests (including doc tests), and a release build. A change is ready when
`make ci` passes locally; remote CI is a cheap mirror, not a requirement.

- **Toolchain**: pinned in `rust-toolchain.toml`; rustup installs it automatically. To bump,
  change `channel`, run `make ci`, fix any new lints, and commit both together.
- **Lock file**: `Cargo.lock` is committed; update it deliberately with `make update`.
- **Remote CI**: push/PR runs one Linux job that calls the same script. To also run the
  macOS/Windows matrix and the beta toolchain:

  ```bash
  gh workflow run ci.yml -f full=true
  ```

- **Docker**: pushes to `main` build a `linux/amd64` image tagged `main` (pulled by the NAS);
  version tags and manual runs (`gh workflow run docker.yml`) build amd64 + arm64.

---

## Release Process

### Pre-Release Checklist

1. **Update Version Numbers**

   Edit all version files:
   ```bash
   # Cargo.toml (workspace)
   vim Cargo.toml

   # Update snap version
   vim snap/snapcraft.yaml

   # Update Debian control
   vim packaging/debian/DEBIAN/control
   ```

2. **Update Changelog**

   Rename the `[Unreleased]` section of `CHANGELOG.md` to the version and start
   a new empty `[Unreleased]` above it. Entries are added there as changes land
   (`make ci` fails a branch with `feat:` or `fix:` commits and no entry), so
   this is only the heading:
   ```markdown
   ## [Unreleased]

   ## [0.1.2] - 2026-11-16

   ### Added
   - New feature description
   ```

   The release workflow uses that section as the GitHub release notes
   (`scripts/changelog-section.sh 0.1.2`).

3. **Run Pre-Release Validation**

   ```bash
   bash scripts/pre-release-check.sh 0.1.2
   ```

   This checks:
   - Version consistency
   - Changelog updates
   - Test suite
   - Code formatting
   - Security audit
   - Documentation

4. **Commit Version Bump**

   ```bash
   git add .
   git commit -m "chore: bump version to 0.1.2"
   git push origin main
   ```

### Creating a Release

1. **Tag the Release**

   ```bash
   git tag -a v0.1.2 -m "Release v0.1.2"
   git push origin v0.1.2
   ```

2. **Monitor Workflows**

   The release workflow will automatically:
   - Create GitHub release
   - Build Windows binaries (x64, ARM64)
   - Build Debian packages (amd64, arm64)
   - Build and publish Snap
   - Build Flatpak bundle
   - Update Homebrew formula
   - Submit to Winget

   Monitor at: https://github.com/devclinton/putio-sync/actions

3. **Verify Release Assets**

   Check that all artifacts uploaded:
   - Windows ZIPs (x64, ARM64)
   - Debian .deb files (amd64, arm64)
   - Flatpak bundle
   - SHA256 checksums

### Post-Release Tasks

1. **Verify Package Availability**

   Test installation on each platform:
   ```bash
   # macOS
   brew upgrade putio-sync

   # Linux (Snap)
   sudo snap refresh putio-sync
   ```

2. **Monitor Package Submissions**

   - **Winget**: Check PR at https://github.com/microsoft/winget-pkgs/pulls
   - **Snap**: Verify at https://snapcraft.io/putio-sync
   - **Homebrew**: Check tap at https://github.com/devclinton/homebrew-putio-sync

3. **Announce Release**

   - Update GitHub release notes if needed
   - Post to discussions (if enabled)
   - Tweet/social media (optional)

---

## Package Management

### Homebrew

**Repository**: https://github.com/devclinton/homebrew-putio-sync

**Automated Updates**: Yes (via `.github/workflows/homebrew.yml`)

**Manual Update** (if needed):
```bash
# Clone tap repository
git clone https://github.com/devclinton/homebrew-putio-sync.git
cd homebrew-putio-sync

# Update Formula/putio-sync.rb
vim Formula/putio-sync.rb

# Update version, URL, and SHA256
git add Formula/putio-sync.rb
git commit -m "Update putio-sync to v0.1.2"
git push
```

### Winget

**Automated Submission**: Yes (via `.github/workflows/winget.yml`)

**Monitor PRs**: https://github.com/microsoft/winget-pkgs/pulls

**Manual Submission** (if needed):
1. Fork https://github.com/microsoft/winget-pkgs
2. Update manifests in `manifests/p/putio/putio-sync/VERSION/`
3. Create pull request
4. Address validation feedback

### Snap

**Store**: https://snapcraft.io/putio-sync

**Automated Publishing**: Yes (via `.github/workflows/snap.yml`)

**Manual Publishing** (if needed):
```bash
snapcraft login
snapcraft upload putio-sync_VERSION.snap --release stable
```

**Channel Management**:
```bash
# List releases
snapcraft releases putio-sync

# Promote from edge to stable
snapcraft promote putio-sync --from-channel edge --to-channel stable
```

### Flatpak

Not on Flathub: it doesn't accept console software. `flatpak.yml` builds a bundle by hand
(`gh workflow run flatpak.yml`); release.yml doesn't call it.

---

## GitHub Secrets

Required secrets for automated workflows:

### HOMEBREW_TAP_TOKEN

**Purpose**: Update Homebrew tap repository

**Permissions**: `repo`, `workflow`

**Setup**:
1. Go to https://github.com/settings/tokens/new
2. Create token with `repo` and `workflow` scopes
3. Add to repository secrets: https://github.com/devclinton/putio-sync/settings/secrets/actions

### WINGET_TOKEN

**Purpose**: Open the winget-pkgs PR for each release (`winget.yml`)

**Permissions**: classic token with `public_repo`; the action forks
`microsoft/winget-pkgs` into the token owner's account

**Before the first release that uses it**: `devclinton.putio-sync` has to exist in
winget-pkgs, so the first version is a manual PR made from `packaging/winget/manifests/`.
Until then the winget job fails with "does not exist in microsoft/winget-pkgs".

### SNAPCRAFT_TOKEN

**Purpose**: Publish to Snap Store

**Setup**:
```bash
snapcraft login
snapcraft export-login --snaps=putio-sync --channels=stable,candidate,beta,edge - > snapcraft-token.txt
# Add contents to GitHub secret
```

### MINISIGN_SECRET_KEY and MINISIGN_PASSWORD

**Purpose**: Sign `SHA256SUMS` in `release-binaries.yml` (feature 055). The updater checks
the signature with the public key built into the binary before it trusts any hash, so a
release without these secrets fails at the "Sign SHA256SUMS" step.

**Status**: done on 2026-11-13. The key ID is 04274C6A5272F89A; `RELEASE_PUBKEY` holds its
public half, and the private key and password are in the maintainer's password manager
(the only copy) and in the two secrets.

**Setup** (once, by the maintainer):
```bash
brew install minisign            # or apt-get install minisign
minisign -G -p minisign.pub -s minisign.key   # asks for the key's password
```
1. Add the whole of `minisign.key` as `MINISIGN_SECRET_KEY` and its password as
   `MINISIGN_PASSWORD` in the repository secrets.
2. Put the second line of `minisign.pub` (the `RW...` key) in the public key constant in
   `putio-sync-update/src/verify.rs`, replacing the placeholder; release builds fail a test
   while it is still the placeholder.
3. Keep `minisign.key` and its password backed up offline. There is no key rotation: installs
   only trust the key they were built with, so a new key means everyone updates by hand once.

**Local checks**: `make release-patches OLD=<dir> NEW=<dir>` builds the patches and
`SHA256SUMS` from two releases' assets (`gh release download v0.2.2 -D <dir>`) without
signing. `scripts/fake-release.sh` signs with the test key in `putio-sync-update/tests/data/`
(password `putio-sync-test`), which must never sign a release.

### GITHUB_TOKEN

**Purpose**: Upload release assets

**Setup**: Automatically provided by GitHub Actions (no manual setup)

---

## Monitoring

### Download Metrics

- **GitHub Releases**: https://github.com/devclinton/putio-sync/releases
- **Snap Store**: https://snapcraft.io/putio-sync/metrics
- **Homebrew**: `brew info putio-sync` shows install count

### Build Status

Monitor workflow runs:
```bash
gh run list --repo devclinton/putio-sync
```

### Issue Tracking

- **Open Issues**: https://github.com/devclinton/putio-sync/issues
- **Pull Requests**: https://github.com/devclinton/putio-sync/pulls

Set up notifications for:
- New issues
- Failed workflows
- Security advisories

---

## Troubleshooting CI/CD

### Release Workflow Fails

**Check**:
1. Workflow logs: https://github.com/devclinton/putio-sync/actions
2. Individual platform workflows
3. Release creation step

**Common Issues**:
- Missing tag
- Invalid version format
- Workflow permissions

### Homebrew Update Fails

**Check**:
- HOMEBREW_TAP_TOKEN is valid
- Tap repository exists
- Formula syntax is correct

**Debug**:
```bash
brew install --build-from-source ./packaging/homebrew/putio-sync.rb
```

### Winget Submission Fails

**Common Issues**:
- Windows binaries not found
- SHA256 mismatch
- Manifest validation errors

**Check PR**:
- Look at automated validation comments
- Fix manifest files locally
- Re-run workflow

### Snap Publishing Fails

**Check**:
- SNAPCRAFT_TOKEN is valid and not expired
- Snap name is registered
- Build succeeded

**Manual publish**:
```bash
snapcraft upload --release=stable putio-sync_VERSION.snap
```

### Debian Build Fails

**Common Issues**:
- Missing dependencies
- Cross-compilation setup
- File permissions

**Test locally**:
```bash
bash packaging/debian/build-deb.sh 0.1.2 amd64
```

---

## Security

### Dependency Updates

**Regular audits**:
```bash
cargo audit
cargo outdated
```

**Update dependencies**:
```bash
cargo update
cargo test
```

### Security Advisories

Monitor:
- https://github.com/devclinton/putio-sync/security/advisories
- Dependabot alerts

**Response Process**:
1. Assess severity
2. Update affected dependencies
3. Test thoroughly
4. Release patch version
5. Notify users if critical

### Code Signing

**Future Enhancement**: Consider code signing for:
- macOS binaries (Apple Developer ID)
- Windows binaries (Authenticode)

Benefits:
- Reduces SmartScreen warnings
- Increases user trust
- Required for some distribution channels

---

## Community Management

### Issue Triage

**Priority Labels**:
- `critical`: Security issues, data loss
- `high`: Major features broken
- `medium`: Minor bugs, enhancement requests
- `low`: Documentation, nice-to-have features

**Response Time Goals**:
- Critical: Within 24 hours
- High: Within 3 days
- Medium: Within 1 week
- Low: Best effort

### Pull Request Review

**Checklist**:
- [ ] Tests pass
- [ ] Code follows style guidelines
- [ ] Documentation updated
- [ ] Entry under [Unreleased] in CHANGELOG.md (if user-facing)
- [ ] No security issues
- [ ] Commit messages are clear

### Communication

**Channels**:
- GitHub Issues: Bug reports, feature requests
- GitHub Discussions: General questions, ideas
- Pull Requests: Code contributions

**Response Templates**:

See `.github/ISSUE_TEMPLATE/` for:
- Bug report template
- Feature request template
- Pull request template

---

## Versioning

Follow [Semantic Versioning](https://semver.org/):

- **MAJOR**: Breaking changes
- **MINOR**: New features (backward compatible)
- **PATCH**: Bug fixes (backward compatible)

Examples:
- `0.1.0` → `0.2.0`: New command added
- `0.1.0` → `0.1.1`: Bug fix in download
- `0.1.0` → `1.0.0`: Breaking CLI changes

---

## Rollback Procedure

If a release has critical issues:

1. **Delete Git Tag**
   ```bash
   git tag -d v0.1.2
   git push origin :refs/tags/v0.1.2
   ```

2. **Delete GitHub Release**
   - Go to releases page
   - Delete the release

3. **Revert Package Submissions**
   - Winget: Close PR if not merged
   - Snap: `snapcraft close putio-sync edge`
   - Homebrew: Revert commit in tap

4. **Fix and Re-Release**
   ```bash
   # Fix the issue
   git commit -m "fix: critical issue"

   # Create patch version
   git tag -a v0.1.3 -m "Release v0.1.3"
   git push origin v0.1.3
   ```

---

## Translations

Two sets of catalogs, both keyed by the English text and filled by the same service:

- Web UI (051): `putio-sync-api/ui/i18n/<code>.json`, extracted by `scripts/i18n-extract.mjs`.
- CLI (060): `putio-sync-cli/i18n/<code>.json`, extracted by the `i18n_catalog` test from
  every `t!` and `msg!` literal in the CLI, doctor and core crates, the clap help text, and
  the doctor's titles and fix labels.

In Rust, `t!("Deleted {0} files", n)` gives the text in the run's language, for printing to
a terminal. `msg!(…)` gives a `Message` for a doctor finding: English where it is stored or
serialized (reports, the API, logs), translated where the CLI prints it. Placeholders are
numbered, and the macro fails the build when their count differs from the arguments.

Never translate: `--json` and `--csv` output, anything given to a `tracing` macro, error
chains (only the `Error:` prefix is translated), and names of commands, flags and values.
`i18n_catalog` fails when `output/json.rs`, `output/csv.rs` or a log call uses `t!`.

After changing a string:

```bash
make i18n                 # refresh both en.json files; make ci fails until they are current
ATRANSLATE_URL=http://<host>:8400 make i18n-translate   # fill the gaps, both sets
```

The CLI run copies a translation the web UI already has, leaves `"y|yes"` (the words that
answer yes, lower-case, `|` between them) to be written by hand, and drops a translation
whose `{0}` placeholders differ from its key. The service has no model for bn, da, fi, he, mr,
ms, nb, pt-PT, sv and ur; those catalogs are written by hand, and so are fil, ha, sw, ta
and te.

---

## Resources

- [Release Script](scripts/pre-release-check.sh)
- [Homebrew Documentation](packaging/homebrew/README.md)
- [Winget Documentation](packaging/winget/README.md)
- [Snap Documentation](snap/README.md)
- [Flatpak Documentation](packaging/flatpak/README.md)
- [Debian Documentation](packaging/debian/README.md)

---

## Questions?

For maintainer-specific questions:
- Open a discussion: https://github.com/devclinton/putio-sync/discussions
- Contact: devclinton@users.noreply.github.com
