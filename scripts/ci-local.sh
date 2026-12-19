#!/usr/bin/env bash
# Local CI gate - the source of truth for merges. GitHub Actions runs this same script.

set -e

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

# Function to print colored output
print_step() {
    echo -e "${BLUE}==>${NC} ${GREEN}$1${NC}"
}

print_error() {
    echo -e "${RED}ERROR:${NC} $1"
}

print_success() {
    echo -e "${GREEN}SUCCESS:${NC} $1"
}

print_warning() {
    echo -e "${YELLOW}WARNING:${NC} $1"
}

# Check if cargo is installed
if ! command -v cargo &> /dev/null; then
    print_error "Cargo is not installed. Please install Rust from https://rustup.rs/"
    exit 1
fi

# Display Rust version
print_step "Rust version information"
if [ -f rust-toolchain.toml ]; then
    echo "Pinned toolchain: $(grep '^channel' rust-toolchain.toml | cut -d'"' -f2)"
fi
rustc --version
cargo --version
echo ""

# CI_GATE_PART splits the gate for CI's parallel jobs: "main" runs everything but the
# lite CLI builds, "lite" runs only those, unset runs it all. CI_SKIP_RELEASE=1 skips
# the release build (pull requests: the Docker and release workflows build release).
PART="${CI_GATE_PART:-all}"
case "$PART" in
    all|main|lite) ;;
    *) print_error "CI_GATE_PART must be all, main or lite, not '$PART'"; exit 1 ;;
esac

if [ "$PART" != lite ]; then
# Repository checks: changelog entries and the Docker build's crate list
print_step "Checking CHANGELOG.md..."
if bash scripts/check-changelog.sh; then
    print_success "Changelog check passed"
else
    print_error "Changelog check failed"
    exit 1
fi
echo ""

print_step "Checking the Dockerfile covers every workspace crate..."
if bash scripts/check-dockerfile-members.sh; then
    print_success "Dockerfile check passed"
else
    print_error "Dockerfile check failed"
    exit 1
fi
echo ""

print_step "Checking the Grafana resources dashboard..."
if bash scripts/check-grafana-dashboard.sh; then
    print_success "Grafana dashboard check passed"
else
    print_error "Grafana dashboard check failed"
    exit 1
fi
echo ""

print_step "Testing the channel listing scripts (feature 075)..."
if python3 -m unittest discover -s scripts/channels/tests -t scripts/channels/tests; then
    print_success "Channel script tests passed"
else
    print_error "Channel script tests failed"
    exit 1
fi
echo ""

# Dependency advisories. Skipped when cargo-audit is not installed
# (cargo install cargo-audit --locked); CI always runs it. Keep the ignore list in
# sync with the audit job in .github/workflows/ci.yml.
if command -v cargo-audit &> /dev/null; then
    print_step "Auditing dependencies..."
    if cargo audit --deny warnings --ignore RUSTSEC-2023-0071 --ignore RUSTSEC-2026-0543; then
        print_success "Dependency audit passed"
    else
        print_error "Dependency audit failed"
        exit 1
    fi
else
    print_warning "cargo-audit not installed; skipping the dependency audit"
fi
echo ""

# Check formatting
print_step "Checking code formatting..."
if cargo fmt --all -- --check; then
    print_success "Code formatting check passed"
else
    print_error "Code formatting check failed. Run 'cargo fmt --all' to fix."
    exit 1
fi
echo ""

# Run clippy
print_step "Running clippy lints..."
if cargo clippy --all-targets --all-features -- -D warnings; then
    print_success "Clippy check passed"
else
    print_error "Clippy check failed. Please fix the warnings above."
    exit 1
fi
echo ""

# Run tests. cargo-nextest runs the test binaries in parallel (cargo test runs them one
# after another); doc tests still need cargo test. Without nextest, plain cargo test.
if command -v cargo-nextest &> /dev/null; then
    print_step "Running tests (nextest)..."
    if cargo nextest run --all-features --no-fail-fast && cargo test --doc --all-features; then
        print_success "All tests passed"
    else
        print_error "Tests failed"
        exit 1
    fi
else
    print_step "Running tests..."
    if cargo test --all-features --no-fail-fast; then
        print_success "All tests passed"
    else
        print_error "Tests failed"
        exit 1
    fi
fi
echo ""
fi

if [ "$PART" != main ]; then
# The CLI-only build (putio-sync-lite) must still build without the daemon and API
# The bare CLI from source, an English-only build, and the lite and lite-plugins release
# editions (which carry the translations, feature 060)
for features in "" hooks hooks,i18n hooks,plugins,i18n; do
    print_step "Checking the lite CLI build (features: ${features:-none})..."
    if cargo clippy -p putio-sync-cli -p putio-sync-doctor --no-default-features --features "$features" --all-targets -- -D warnings \
        && cargo test -p putio-sync-cli -p putio-sync-doctor --no-default-features --features "$features"; then
        print_success "Lite CLI build (features: ${features:-none}) passed"
    else
        print_error "Lite CLI build (features: ${features:-none}) failed"
        exit 1
    fi
    echo ""
done
fi

# Build release
if [ "$PART" != lite ] && [ "${CI_SKIP_RELEASE:-}" != 1 ]; then
    print_step "Building release binary..."
    if cargo build --release; then
        print_success "Release build successful"
    else
        print_error "Release build failed"
        exit 1
    fi
    echo ""
fi

print_success "All CI checks passed!"
echo ""
echo "Your code is ready to be committed and pushed."
