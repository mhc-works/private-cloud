#!/usr/bin/env bash
# Tests the Backup with its real image: it backs up a Core to a disk and to an S3 server in a container, and restores it.
# Everything is removed at the end. The tests are in core/tests/integration/backup_service.rs.
# Usage: deploy/backup-test.sh [image:tag]    Without an argument it builds the image. Needs Docker, Cargo and openssl.
# The last line is "OK" or "ERROR: ...".
set -euo pipefail
cd "$(dirname "$0")/../core"

fail() { echo "ERROR: $*"; exit 1; }

built_image="private-cloud-backup-test-$$:test"
export BACKUP_IMAGE="${1:-$built_image}"
trap 'docker image rm "$built_image" >/dev/null 2>&1 || true' EXIT
if [ "$BACKUP_IMAGE" = "$built_image" ]; then
  docker build --quiet --tag "$built_image" --target backup . >/dev/null || fail "the image of the Backup does not build"
fi
cargo test --locked --test integration -- --ignored backup_service || fail "a test of the Backup failed"
echo OK
