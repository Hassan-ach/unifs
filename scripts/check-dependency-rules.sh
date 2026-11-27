#!/usr/bin/env bash

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

violations=0
note() { echo "dependency-rules: $*" >&2; }
fail() { note "FAIL: $*"; violations=$((violations + 1)); }

if ! METADATA_JSON="$(cargo metadata --format-version=1)"; then
  note "FAIL: cargo metadata failed; the dependency rules cannot be verified"
  exit 1
fi

PACKAGES=()
SPECS=()
while IFS= read -r spec; do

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

    if ! already_unverified "$from"; then
      UNVERIFIED+=("$from")
      fail "cannot verify \`$from\` (cargo tree failed): $tree"
    fi
    return 1
  fi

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

for pkg in "${PACKAGES[@]}"; do
  [[ "$pkg" == "unifs-desktop" ]] && continue
  for ui in "${UI_CRATES[@]}"; do
    if has_dependency "$pkg" "$ui"; then
      fail "rule 1 — \`$pkg\` must not depend on \`$ui\` (UI isolation)"
    fi
  done
done

for ui in "${UI_CRATES[@]}"; do

  has_package "$ui" || continue
  deps=()
  while IFS= read -r dep; do
    dep="${dep%$'\r'}"
    [[ -z "$dep" ]] && continue
    deps+=("$dep")
  done < <(direct_workspace_deps "$ui")

  for dep in ${deps[@]+"${deps[@]}"}; do
    if [[ "$dep" != "unifs-protocol" && "$dep" != "unifs-types" ]]; then
      fail "rule 2 — \`$ui\` has forbidden workspace dependency \`$dep\`"
    fi
  done
done

for eng in "${ENGINE[@]}"; do
  has_package "$eng" || continue
  for prov in "${PROVIDER_IMPL[@]}"; do
    if has_dependency "$eng" "$prov"; then
      fail "rule 3 — engine crate \`$eng\` must not depend on \`$prov\`"
    fi
  done
done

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
