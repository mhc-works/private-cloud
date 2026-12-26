#!/usr/bin/env bash
# The whole check in one command; CI and the pre-push hook run the same. The last line is "OK" or "ERROR: ...".
# The tests start Postgres in Docker themselves and compare vertrag/openapi.yaml with the Rust types.
set -u
cd "$(dirname "$0")/.." || exit 1
if cargo fmt --check \
  && cargo clippy --locked --all-targets -- --deny warnings \
  && cargo test --locked \
  && cargo deny --locked check; then
  echo "OK"
else
  echo "ERROR: check failed (see the lines above)"
  exit 1
fi
