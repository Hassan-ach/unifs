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
        test test-daemon test-ipc test-all \
        clippy clippy-daemon clippy-ipc \
        fmt fmt-check clean run-daemon run-daemon-release \
        check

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
	@echo "Config: UNIFS_DAEMON_ADDR, UNIFS_DAEMON_TOKEN, RUST_LOG"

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
	$(CARGO) test -p daemon

test-ipc: ## Run IPC crate tests
	$(CARGO) test -p ipc

test-protocol: ## Run protocol crate tests
	$(CARGO) test -p protocol

# ---------------------------------------------------------------------------
# Lint / clippy targets
# ---------------------------------------------------------------------------

clippy: clippy-daemon clippy-ipc clippy-protocol ## Run clippy on all workspace crates (-D warnings)

clippy-daemon: ## Run clippy on daemon crate
	$(CARGO) clippy -p daemon -- -D warnings

clippy-ipc: ## Run clippy on ipc crate
	$(CARGO) clippy -p ipc -- -D warnings

clippy-protocol: ## Run clippy on protocol crate
	$(CARGO) clippy -p protocol -- -D warnings

# ---------------------------------------------------------------------------
# Format targets
# ---------------------------------------------------------------------------

fmt: ## Format all workspace code
	$(CARGO) fmt --all

fmt-check: ## Check formatting without applying changes
	$(CARGO) fmt --all -- --check

# ---------------------------------------------------------------------------
# Check targets
# ---------------------------------------------------------------------------

check: ## Check all workspace crates compile (no codegen)
	$(CARGO) check --workspace

check-daemon: ## Check daemon crate compiles
	$(CARGO) check -p daemon

# ---------------------------------------------------------------------------
# Run targets
# ---------------------------------------------------------------------------

run-daemon: build-daemon ## Run the unifs daemon (debug profile)
	$(DAEMON_BIN_PATH)

run-daemon-release: build-daemon-release ## Run the unifs daemon (release profile)
	$(DAEMON_BIN_PATH)

run-daemon-env: ## Run daemon with example environment variables
	UNIFS_DAEMON_TOKEN=dev-token \
	UNIFS_DAEMON_ADDR=127.0.0.1:8765 \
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

ci: fmt-check clippy test-all ## CI workflow: fmt check, clippy, all tests

release: build-release ## Build release profile for all crates

.PHONY: all help build build-release build-daemon build-daemon-release \
        install install-daemon uninstall \
        test test-all test-daemon test-ipc test-protocol \
        clippy clippy-daemon clippy-ipc clippy-protocol \
        fmt fmt-check clean run-daemon run-daemon-release run-daemon-env \
        clean-daemon dev ci release check check-daemon
