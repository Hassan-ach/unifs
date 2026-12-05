#!/usr/bin/env bash
# Regenerates the rustdoc pages the book links to, and copies them into the
# book source so mdBook serves them alongside the chapters.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

cargo doc --workspace --no-deps

rm -rf docs/src/api
cp -r target/doc docs/src/api
