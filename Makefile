# Unifs Makefile
#
# Common build, test, install, and development workflow commands for the
# unifs daemon and workspace.
#
# Usage: make <target>
#
# Variables (override via environment or command line):
#   CARGO       Cargo binary (default: cargo)
#   PREFIX      Install prefix (default: /usr/local)
#   DESTDIR     Staging directory for installs (default: empty)
#   BUILD_PROFILE  cargo build profile: dev or release (default: dev)

SHELL := /usr/bin/env bash
.SHELLFLAGS := -euo pipefail -c

CARGO ?= cargo
PREFIX ?= /usr/local
DESTDIR ?=
BUILD_PROFILE ?= dev

DAEMON_BIN := unifsd
DAEMON_CRATE := crates/daemon
DAEMON_TARGET := $(if $(filter release,$(BUILD_PROFILE)),release,debug)
DAEMON_BIN_PATH := target/$(DAEMON_TARGET)/$(DAEMON_BIN)

.PHONY: all help build build-release build-daemon build-daemon-release \
        install install-daemon uninstall \
        test test-daemon test-ipc test-all test-ui-nsh \
        clippy clippy-daemon clippy-ipc clippy-ui-nsh \
        fmt fmt-check clean run-daemon run-daemon-release \
        check check-ui-nsh

all: help

help: ## Show available make targets
	@echo "Unifs Makefile"
	@echo ""
	@echo "Usage: make <target> [VAR=value]"
	@echo ""
	@echo "Variables:"
	@echo "  CARGO          Cargo binary (default: cargo)"
	@echo "  PREFIX         Install prefix (default: /usr/local)"
	@echo "  DESTDIR        Staging directory for installs (default: empty)"
	@echo "  BUILD_PROFILE  dev or release (default: dev)"
	@echo ""
	@echo "Targets:"
	@awk 'BEGIN {FS = ":.*##"; printf "  %-22s %s\n", "TARGET", "DESCRIPTION"} \
		/^[a-zA-Z_-]+:.*?##/ { printf "  %-22s %s\n", $$1, $$2 }' $(MAKEFILE_LIST)

# ---------------------------------------------------------------------------
# Build targets
# ---------------------------------------------------------------------------

build: ## Build all workspace crates in debug profile
	$(CARGO) build --workspace

build-release: ## Build all workspace crates in release profile
	$(CARGO) build --workspace --release

build-daemon: ## Build the unifs daemon binary (current profile)
	$(CARGO) build -p daemon --profile $(BUILD_PROFILE)

build-daemon-release: ## Build the unifs daemon binary in release profile
	$(CARGO) build -p daemon --release

# ---------------------------------------------------------------------------
# Install / uninstall targets
# ---------------------------------------------------------------------------

install: install-daemon ## Install the unifsd binary to PREFIX/bin

install-daemon: build-daemon-release ## Install unifsd to $(PREFIX)/bin
	@echo "Installing $(DAEMON_BIN) to $(DESTDIR)$(PREFIX)/bin"
	install -d -m 0755 "$(DESTDIR)$(PREFIX)/bin"
	install -m 0755 "$(DAEMON_BIN_PATH)" "$(DESTDIR)$(PREFIX)/bin/$(DAEMON_BIN)"
	@echo "Installed $(DAEMON_BIN) to $(DESTDIR)$(PREFIX)/bin/$(DAEMON_BIN)"
	@echo "Run: $(DAEMON_BIN) --help"
	@echo "Config: UNIFS_SOCKET, RUST_LOG"

uninstall: ## Remove unifsd from PREFIX/bin
	rm -f "$(DESTDIR)$(PREFIX)/bin/$(DAEMON_BIN)"
	@echo "Removed $(DESTDIR)$(PREFIX)/bin/$(DAEMON_BIN)"

# ---------------------------------------------------------------------------
# Test targets
# ---------------------------------------------------------------------------

test: test-all ## Run all workspace tests

test-all: ## Run all workspace tests
	$(CARGO) test --workspace

test-daemon: ## Run daemon crate tests
	$(CARGO) test -p daemon --all-targets

test-cli: ## Run CLI crate tests
	$(CARGO) test -p ui-cli --all-targets

test-ipc: ## Run IPC crate tests
	$(CARGO) test -p ipc --all-targets

test-app: ## Run app crate tests
	$(CARGO) test -p app --all-targets --features testkit/test-util

test-core: ## Run core library crate tests
	$(CARGO) test -p types -p protocol -p support -p crypto -p db -p vault -p storage -p sync -p vfs -p media --all-targets

test-providers: ## Run provider crate tests
	$(CARGO) test -p provider-api -p provider-local -p provider-gdrive -p oauth-kit -p credstore -p testkit --all-targets --features testkit/test-util

test-ui-nsh: ## Run the NSH desktop client tests
	$(CARGO) test -p ui-nsh --all-targets

# ---------------------------------------------------------------------------
# Lint / clippy targets
# ---------------------------------------------------------------------------

clippy: ## Run clippy on the whole workspace
	$(CARGO) clippy --workspace --all-targets -- -D warnings

clippy-daemon: ## Run clippy on daemon
	$(CARGO) clippy -p daemon --all-targets -- -D warnings

clippy-cli: ## Run clippy on CLI
	$(CARGO) clippy -p ui-cli --all-targets -- -D warnings

clippy-ipc: ## Run clippy on IPC
	$(CARGO) clippy -p ipc --all-targets -- -D warnings

clippy-app: ## Run clippy on app
	$(CARGO) clippy -p app --all-targets --features testkit/test-util -- -D warnings

clippy-ui-nsh: ## Run clippy on the NSH desktop client
	$(CARGO) clippy -p ui-nsh --all-targets -- -D warnings

# ---------------------------------------------------------------------------
# Format targets
# ---------------------------------------------------------------------------

fmt: ## Format all workspace code
	$(CARGO) fmt --all

fmt-check: ## Check formatting without applying changes
	bash scripts/ci/fmt.sh

# ---------------------------------------------------------------------------
# Check targets (same clippy + tests as CI jobs)
# ---------------------------------------------------------------------------

check: ## Compile the workspace without codegen
	$(CARGO) check --workspace

check-daemon: ## Clippy and test the daemon (CI daemon job)
	bash scripts/ci/check-crate.sh daemon

check-cli: ## Clippy and test the CLI (CI cli job)
	bash scripts/ci/check-crate.sh ui-cli

check-ipc: ## Clippy and test IPC (CI ipc job)
	bash scripts/ci/check-crate.sh ipc

check-app: ## Clippy and test app (CI app job)
	bash scripts/ci/check-crate.sh --features testkit/test-util app

check-core: ## Clippy and test core libraries (CI core job)
	bash scripts/ci/check-crate.sh types protocol support crypto db vault storage sync vfs media

check-providers: ## Clippy and test providers (CI providers job)
	bash scripts/ci/check-crate.sh --features testkit/test-util provider-api provider-local provider-gdrive oauth-kit credstore testkit

check-ui-nsh: ## Clippy and test the NSH desktop client (CI ui-nsh job)
	bash scripts/ci/check-crate.sh ui-nsh

check-security: ## cargo deny and cargo audit (CI security job)
	bash scripts/ci/security.sh

check-deps: ## Check crate dependency rules (CI dependency-rules job)
	bash scripts/check-dependency-rules.sh

check-coverage: ## Generate lcov coverage report (CI coverage job)
	$(CARGO) llvm-cov --workspace --all-targets --features testkit/test-util --lcov --output-path lcov.info --fail-under-lines 80

check-checks: fmt-check check-deps ## Run format and dependency-rule checks (CI Checks workflow)

check-tests: check-daemon check-cli check-ipc check-app check-core check-providers check-ui-nsh ## Run all crate clippy and test jobs (CI Tests workflow)

# ---------------------------------------------------------------------------
# Docs targets
# ---------------------------------------------------------------------------

docs: ## Build the mdBook documentation
	mdbook build docs

docs-serve: ## Serve the mdBook documentation locally
	mdbook serve docs

# ---------------------------------------------------------------------------
# Run targets
# ---------------------------------------------------------------------------

run-daemon: build-daemon ## Run the unifs daemon (debug profile)
	$(DAEMON_BIN_PATH)

run-daemon-release: build-daemon-release ## Run the unifs daemon (release profile)
	$(DAEMON_BIN_PATH)

run-daemon-env: ## Run daemon with example environment variables
	UNIFS_SOCKET=/tmp/unifs.sock \
	RUST_LOG=debug \
	$(DAEMON_BIN_PATH)

# ---------------------------------------------------------------------------
# Clean targets
# ---------------------------------------------------------------------------

clean: ## Remove all build artifacts
	$(CARGO) clean
	rm -rf target/ target-install/ .tmp/ crates/web/dist/
	@echo "Cleaned build artifacts"

clean-daemon: ## Clean daemon crate artifacts only
	$(CARGO) clean -p daemon
	@echo "Cleaned daemon artifacts"

# ---------------------------------------------------------------------------
# Workflow targets
# ---------------------------------------------------------------------------

dev: fmt-check clippy test build-daemon ## Full dev workflow: fmt, clippy, test, build

ci: check-checks check-tests check-security ## Full local CI suite (Checks, Tests, Security)

release: build-release ## Build release profile for all crates

.PHONY: all help build build-release build-daemon build-daemon-release \
        install install-daemon uninstall \
        test         test-all test-daemon test-cli test-ipc test-app test-core test-providers test-ui-nsh \
        clippy clippy-daemon clippy-cli clippy-ipc clippy-app clippy-ui-nsh \
        fmt fmt-check clean run-daemon run-daemon-release run-daemon-env \
        clean-daemon dev ci release check \
        docs docs-serve \
        check-daemon check-cli check-ipc check-app check-core check-providers check-ui-nsh check-security \
        check-deps check-coverage check-checks check-tests
