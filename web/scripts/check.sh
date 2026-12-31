#!/usr/bin/env bash
# The whole check in one command; CI and the pre-push hook run the same. The last line is "OK" or "ERROR: ...".
# Packages of the lock file, API client and design tokens up to date, tests of the logic, build. The build also checks that
# every text exists in English and German. Needs Node, and JDK 17 for the API client. The test in a real browser is
# scripts/browser-test.sh.
set -u
cd "$(dirname "$0")/.." || exit 1
if npm ci --no-audit --no-fund \
  && scripts/gen.sh --check \
  && node scripts/tokens.mjs --check \
  && node --test 'src/logic/*.test.ts' \
  && npm run build; then
  echo "OK"
else
  echo "ERROR: check failed (see the lines above)"
  exit 1
fi
