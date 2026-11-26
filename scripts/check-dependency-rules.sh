#!/usr/bin/env bash
# Enforces technical-spec.md section 3.2 dependency rules and the
# dev-dependency-only rule of specs/unifs-testkit.md section 2.1 via `cargo tree`.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

violations=0
note() { echo "dependency-rules: $*" >&2; }
fail() { note "FAIL: $*"; violations=$((violations + 1)); }

# Read the metadata once. A rule that cannot be checked must not pass
# silently, so a failed read stops the script before any rule runs.
if ! METADATA_JSON="$(cargo metadata --format-version=1)"; then
  note "FAIL: cargo metadata failed; the dependency rules cannot be verified"
  exit 1
fi

# Only workspace members are subject to the rules. The dependency graph also
# holds third-party crates, and several of those names exist at more than one
# version, so `cargo tree -p <name>` is ambiguous for them. Keep the
# unambiguous `name@version` spec for the tree calls.
PACKAGES=()
SPECS=()
while IFS= read -r spec; do
  # Git Bash on Windows keeps the CR from CRLF jq output. That CR is not a
  # valid package character, so cargo tree and the rule 2 name compare fail.
  spec="${spec%$'\r'}"
  [[ -z "$spec" ]] && continue
  SPECS+=("$spec")
  PACKAGES+=("${spec%@*}")
done < <(jq -r '
  .workspace_members[] as $id
  | .packages[] | select(.id == $id) | "\(.name)@\(.version)"
' <<<"$METADATA_JSON" | sort -u)

has_package() {
  local name="$1"
  local i
  for i in "${!PACKAGES[@]}"; do
    [[ "${PACKAGES[$i]}" == "$name" ]] && return 0
  done
  return 1
}

package_spec() {
  local name="$1"
  local i
  for i in "${!PACKAGES[@]}"; do
    if [[ "${PACKAGES[$i]}" == "$name" ]]; then
      printf '%s\n' "${SPECS[$i]}"
      return 0
    fi
  done
  return 1
}

UNVERIFIED=()
already_unverified() {
  local package
  for package in ${UNVERIFIED[@]+"${UNVERIFIED[@]}"}; do
    [[ "$package" == "$1" ]] && return 0
  done
  return 1
}

has_dependency() {
  local from="$1"
  local to="$2"
  [[ "$from" == "$to" ]] && return 1
  local spec
  if ! spec="$(package_spec "$from")"; then
    fail "no workspace package named \`$from\`"
    return 1
  fi
  local tree
  if ! tree="$(cargo tree -p "$spec" --edges normal 2>&1)"; then
    # An unchecked rule is not a satisfied rule: count it once per package
    # rather than once per rule that consults it.
    if ! already_unverified "$from"; then
      UNVERIFIED+=("$from")
      fail "cannot verify \`$from\` (cargo tree failed): $tree"
    fi
    return 1
  fi
  # Match only dependency lines (indented), not the crate root line.
  # ASCII prefixes are what cargo prints when stdout is not a terminal.
  grep -E '^[[:space:]]|[├└│|`+]' <<<"$tree" | grep -qE "${to} v"
}

direct_workspace_deps() {
  local pkg="$1"
  jq -r --arg p "$pkg" '
    .packages[] | select(.name == $p) |
    .dependencies[] | select(.path != null) | .name
  ' <<<"$METADATA_JSON"
}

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
  # Skip UI crates that aren't in this workspace — a test fixture may not
  # include them, and `direct_workspace_deps` would return nothing anyway.
  has_package "$ui" || continue
  deps=()
  while IFS= read -r dep; do
    dep="${dep%$'\r'}"
    [[ -z "$dep" ]] && continue
    deps+=("$dep")
  done < <(direct_workspace_deps "$ui")
  # Guard against the empty-array nounset pitfall: `${deps[@]}` with
  # `set -u` is an unbound variable when `deps` has no elements.
  for dep in ${deps[@]+"${deps[@]}"}; do
    if [[ "$dep" != "unifs-protocol" && "$dep" != "unifs-types" ]]; then
      fail "rule 2 — \`$ui\` has forbidden workspace dependency \`$dep\`"
    fi
  done
done

# Rule 3: engine crates never depend on concrete providers (only unifs-app wires them).
for eng in "${ENGINE[@]}"; do
  has_package "$eng" || continue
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
