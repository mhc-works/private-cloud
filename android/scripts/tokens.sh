#!/usr/bin/env bash
# Generates logic/src/generated/.../DesignTokens.kt from vertrag/design-tokens.json. With --check it only checks that the file is up to date.
set -eu
cd "$(dirname "$0")/.."
if [ "${1:-}" = "--check" ]; then
  ./gradlew --no-daemon -q :logic:checkTokens
else
  ./gradlew --no-daemon -q :logic:generateTokens
fi
