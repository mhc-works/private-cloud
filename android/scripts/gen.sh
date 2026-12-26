#!/usr/bin/env bash
# Generates the API client (api/src/generated) from vertrag/openapi.yaml. With --check it only checks that the client is up to date.
# Uses the OpenAPI Generator (Gradle plugin, version in gradle/libs.versions.toml).
set -eu
cd "$(dirname "$0")/.."
output=$(mktemp -d); trap 'rm -rf "$output"' EXIT
./gradlew --no-daemon -q :api:openApiGenerate -PgeneratorOutput="$output/client" ${ANDROID_OPENAPI:+-PcontractFile="$ANDROID_OPENAPI"} >"$output/gradle.log" 2>&1 \
  || { cat "$output/gradle.log" >&2; echo "ERROR: the API client could not be generated" >&2; exit 1; }
if [ "${1:-}" = "--check" ]; then
  diff -ru api/src/generated/kotlin "$output/client/kotlin" \
    || { echo "ERROR: api/src/generated is not generated from vertrag/openapi.yaml; run android/scripts/gen.sh" >&2; exit 1; }
else
  rm -rf api/src/generated
  mkdir -p api/src/generated
  cp -r "$output/client/kotlin" api/src/generated/kotlin
fi
