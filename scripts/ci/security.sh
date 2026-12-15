#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

cargo deny check

AUDIT_DB="${HOME}/.cargo/advisory-db"
if [[ -e "$AUDIT_DB" ]] && ! git -C "$AUDIT_DB" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  rm -rf "$AUDIT_DB"
fi
cargo audit
