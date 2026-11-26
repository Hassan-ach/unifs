#!/usr/bin/env bash
# Enforces technical-spec.md section 3.2 dependency rules and the
# dev-dependency-only rule of specs/unifs-testkit.md section 2.1 via `cargo tree`.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

metadata() {
  cargo metadata --format-version=1 "$@"
}

PACKAGES=()
while IFS= read -r package; do
  # Git Bash on Windows keeps the CR from CRLF jq output. That CR is not a
  # valid package character, so cargo tree and the rule 2 name compare fail.
  package="${package%$'\r'}"
  [[ -z "$package" ]] && continue
  PACKAGES+=("$package")
done < <(metadata | jq -r '.packages[].name' | sort -u)

has_dependency() {
  local from="$1"
  local to="$2"
  [[ "$from" == "$to" ]] && return 1
  local tree
  if ! tree="$(cargo tree -p "$from" --edges normal 2>&1)"; then
    note "cargo tree failed for $from (cannot verify dependency on $to): $tree"
    return 1
  fi
  # Match only dependency lines (indented), not the crate root line.
  # ASCII prefixes are what cargo prints when stdout is not a terminal.
  grep -E '^[[:space:]]|[├└│|`+]' <<<"$tree" | grep -qE "${to} v"
}

direct_workspace_deps() {
  local pkg="$1"
  metadata | jq -r --arg p "$pkg" '
    .packages[] | select(.name == $p) |
    .dependencies[] | select(.path != null) | .name
  '
}

violations=0
note() { echo "dependency-rules: $*" >&2; }
fail() { note "FAIL: $*"; violations=$((violations + 1)); }

UI_CRATES=(unifs-ui-gpui)
PROVIDER_IMPL=(unifs-provider-gdrive unifs-provider-mock)
ENGINE=(
  unifs-types
  unifs-support
  unifs-protocol
  unifs-provider-api
  unifs-oauth-kit
  unifs-credstore
  unifs-crypto
  unifs-vault
  unifs-db
  unifs-media
  unifs-storage
  unifs-sync
  unifs-vfs
)

# Rule 1: only unifs-desktop may depend on unifs-ui-*.
for pkg in "${PACKAGES[@]}"; do
  [[ "$pkg" == "unifs-desktop" ]] && continue
  for ui in "${UI_CRATES[@]}"; do
    if has_dependency "$pkg" "$ui"; then
      fail "rule 1 — \`$pkg\` must not depend on \`$ui\` (UI isolation)"
    fi
  done
done

# Rule 2: unifs-ui-* may depend only on unifs-protocol and unifs-types.
for ui in "${UI_CRATES[@]}"; do
  deps=()
  while IFS= read -r dep; do
    dep="${dep%$'\r'}"
    [[ -z "$dep" ]] && continue
    deps+=("$dep")
  done < <(direct_workspace_deps "$ui")
  for dep in "${deps[@]}"; do
    if [[ "$dep" != "unifs-protocol" && "$dep" != "unifs-types" ]]; then
      fail "rule 2 — \`$ui\` has forbidden workspace dependency \`$dep\`"
    fi
  done
done

# Rule 3: engine crates never depend on concrete providers (only unifs-app wires them).
for eng in "${ENGINE[@]}"; do
  for prov in "${PROVIDER_IMPL[@]}"; do
    if has_dependency "$eng" "$prov"; then
      fail "rule 3 — engine crate \`$eng\` must not depend on \`$prov\`"
    fi
  done
done

# Rule 4: unifs-testkit is a dev-dependency only (specs/unifs-testkit.md 2.1).
for pkg in "${PACKAGES[@]}"; do
  [[ "$pkg" == "unifs-testkit" ]] && continue
  if has_dependency "$pkg" "unifs-testkit"; then
    fail "rule 4 — \`$pkg\` must not depend on \`unifs-testkit\` outside dev-dependencies"
  fi
done

if [[ "$violations" -gt 0 ]]; then
  note "$violations violation(s)"
  exit 1
fi

note "OK — all dependency rules satisfied"
exit 0