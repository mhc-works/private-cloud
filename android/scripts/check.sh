#!/usr/bin/env bash
# The whole check in one command; CI and the pre-push hook run the same. The last line is "OK" or "ERROR: ...".
# Format of the Kotlin code, API client and design tokens up to date, tests of the logic, debug package. Building the
# package also checks that every text exists in English and German. It needs the Android SDK
# (ANDROID_HOME, or sdk.dir in android/local.properties).
# Without the SDK a local check skips the package and says so; in the CI (CI=true) a missing SDK is an error.
set -u
cd "$(dirname "$0")/.." || exit 1
log=$(mktemp); trap 'rm -f "$log"' EXIT

fail() { tail -60 "$log"; echo "ERROR: $1"; exit 1; }
has_sdk() { [ -n "${ANDROID_HOME:-}${ANDROID_SDK_ROOT:-}" ] || grep -qs '^sdk.dir=' local.properties; }

{ scripts/gen.sh --check && scripts/gen-selftest.sh && ./gradlew --no-daemon -q ktlint :logic:check; } >"$log" 2>&1 \
  || fail "check failed (see the lines above)"

if has_sdk; then
  ./gradlew --no-daemon -q :app:assembleDebug >"$log" 2>&1 || fail "the package could not be built (see the lines above)"
  # Gradle writes the application ID next to the package.
  grep -q '"applicationId": "com.mhc_works.privatecloud"' app/build/outputs/apk/debug/output-metadata.json \
    || fail "the package does not have the application ID com.mhc_works.privatecloud"
  echo "OK"
elif [ "${CI:-}" = "true" ]; then
  fail "no Android SDK in the CI"
else
  echo "OK (without the package and the check of the translations: no Android SDK found)"
fi
