# Homebrew Formula for putio-sync

This directory holds a template of the Homebrew formula for `putio-sync`. The version, URL and
checksum in it are placeholders: `.github/workflows/homebrew.yml` fills them in for each release
and pushes the result to the tap, which is live. The formula builds from source (it needs
Rust), so `brew install` takes a few minutes.

## Installation (for users)

Users install putio-sync from the [tap](https://github.com/devclinton/homebrew-putio-sync) with:

```bash
brew tap devclinton/putio-sync
brew install putio-sync
```

Or install directly from the repository URL:

```bash
brew install devclinton/putio-sync/putio-sync
```

## Local Testing (for maintainers)

### Testing with a local build

For development and testing purposes, you can test the formula locally:

```bash
# Test the formula audit
brew audit --strict --online ./packaging/homebrew/putio-sync.rb

# Install from the local formula (requires a valid tarball URL or tag)
brew install --build-from-source ./packaging/homebrew/putio-sync.rb

# Uninstall after testing
brew uninstall putio-sync
```

### Testing with a local git checkout

For testing during development without a release:

```bash
# Create a temporary formula pointing to HEAD
brew install --HEAD --build-from-source ./packaging/homebrew/putio-sync.rb
```

### Updating the Formula

When releasing a new version:

The release workflow updates the tap's copy of `version`, `url` and `sha256` on its own. Do
not edit those fields here by hand.

To generate the SHA256 checksum manually:

```bash
curl -L https://github.com/devclinton/putio-sync/archive/refs/tags/v<version>.tar.gz | shasum -a 256
```

## Tap Repository

The tap is live at `https://github.com/devclinton/homebrew-putio-sync`.

This follows Homebrew's convention of `homebrew-<tap-name>`.

## Automated Updates

The GitHub Actions workflow `.github/workflows/homebrew.yml` automatically updates the formula in the tap repository when a new release is published.
