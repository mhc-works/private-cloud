#!/usr/bin/env bash
# Generates the API client (src/api/generated) from vertrag/openapi.yaml. With --check it only checks that the client is
# up to date. Uses the OpenAPI Generator of the Android App (android/api/build.gradle.kts). Needs JDK 17.
set -eu
cd "$(dirname "$0")/.."
output=$(mktemp -d); trap 'rm -rf "$output"' EXIT
(cd ../android && ./gradlew --no-daemon -q :api:generateWebClient -PgeneratorOutput="$output/client") >"$output/gradle.log" 2>&1 \
  || { cat "$output/gradle.log" >&2; echo "ERROR: the API client could not be generated" >&2; exit 1; }
rm -r "$output/client/.openapi-generator" "$output/client/.openapi-generator-ignore"
if [ "${1:-}" = "--check" ]; then
  diff -ru src/api/generated "$output/client" \
    || { echo "ERROR: src/api/generated is not generated from vertrag/openapi.yaml; run web/scripts/gen.sh" >&2; exit 1; }
else
  rm -rf src/api/generated
  cp -r "$output/client" src/api/generated
fi
