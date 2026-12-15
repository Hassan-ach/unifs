#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

FEATURES=""
if [[ "${1:-}" == "--features" ]]; then
  shift
  FEATURES="$1"
  shift
fi

if [[ "$#" -eq 0 ]]; then
  echo "usage: $0 [--features FEATURES] CRATE [CRATE...]" >&2
  exit 2
fi

packages=()
for crate in "$@"; do
  packages+=(-p "$crate")
done

if [[ -n "$FEATURES" ]]; then
  cargo clippy "${packages[@]}" --all-targets --features "$FEATURES" -- -D warnings
else
  cargo clippy "${packages[@]}" --all-targets -- -D warnings
fi

if cargo nextest --help >/dev/null 2>&1; then
  if [[ -n "$FEATURES" ]]; then
    cargo nextest run "${packages[@]}" --all-targets --features "$FEATURES"
  else
    cargo nextest run "${packages[@]}" --all-targets
  fi
else
  if [[ -n "$FEATURES" ]]; then
    cargo test "${packages[@]}" --all-targets --features "$FEATURES"
  else
    cargo test "${packages[@]}" --all-targets
  fi
fi
