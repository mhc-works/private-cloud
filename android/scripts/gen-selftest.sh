#!/usr/bin/env bash
# Checks the check: `gen.sh --check` must pass with the unchanged contract and fail with a changed one.
set -eu
cd "$(dirname "$0")/.."
contracts=$(mktemp -d); trap 'rm -rf "$contracts"' EXIT
cp ../vertrag/openapi.yaml "$contracts/same.yaml"
sed 's/get_status/get_status_changed/' ../vertrag/openapi.yaml > "$contracts/changed.yaml"
if cmp -s "$contracts/same.yaml" "$contracts/changed.yaml"; then
  echo "ERROR: the self-test does not change the contract" >&2; exit 1
fi
ANDROID_OPENAPI="$contracts/same.yaml" scripts/gen.sh --check >/dev/null 2>&1 \
  || { echo "ERROR: gen.sh --check fails with the unchanged contract" >&2; exit 1; }
if ANDROID_OPENAPI="$contracts/changed.yaml" scripts/gen.sh --check >/dev/null 2>&1; then
  echo "ERROR: gen.sh --check does not notice a changed contract" >&2; exit 1
fi
echo "gen-selftest ok"
