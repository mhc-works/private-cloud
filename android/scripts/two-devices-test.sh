#!/usr/bin/env bash
# Two devices against the real Core: starts Postgres in Docker, builds and starts the Core, creates a User and runs the
# scenarios of vertrag/two-devices.json with two Web Apps (web/two-devices-test), two Android Apps, and one of each
# (TwoDevicesTest). The Web Apps run in Node and in Chromium, with its database. Everything is removed at the end. Needs
# Docker, the Rust toolchain, JDK 17, Node, and in web/: npm ci, npx playwright install chromium.
# The last line is "OK" or "ERROR: ...".
set -euo pipefail
cd "$(dirname "$0")/../.."

readonly START_ATTEMPTS=120 # with a pause of half a second
container="private-cloud-two-devices-$$"
password="only-for-tests"
work_directory=$(mktemp -d)
core_log="$work_directory/core.log"
core_pid=""

fail() { echo "ERROR: $1"; exit 1; }
clean_up() {
  [ -z "$core_pid" ] || kill "$core_pid" 2>/dev/null || true
  docker rm -f "$container" >/dev/null 2>&1 || true
  rm -rf "$work_directory"
}
trap clean_up EXIT
wait_for() { # description, command
  local attempt
  for ((attempt = 0; attempt < START_ATTEMPTS; attempt++)); do
    "${@:2}" >/dev/null 2>&1 && return
    sleep 0.5
  done
  fail "$1 does not start"
}

(cd core && cargo build --quiet --locked) || # there, so that core/rust-toolchain.toml counts
  fail "the Core does not build"
core="${CARGO_TARGET_DIR:-core/target}/debug/private-cloud-core"

docker run -d --rm --name "$container" --publish 127.0.0.1::5432 --env "POSTGRES_PASSWORD=$password" \
  postgres:17-alpine -c fsync=off >/dev/null || fail "Docker does not start Postgres"
# Over TCP: while the image prepares the database, Postgres listens only on its socket.
wait_for Postgres docker exec "$container" pg_isready -h 127.0.0.1 -U postgres
database_address=$(docker port "$container" 5432)

CORE_MIGRATION_DATABASE_URL="postgres://postgres:$password@$database_address/postgres" "$core" migrate >/dev/null \
  || fail "the migration fails"
docker exec -i -e CORE_DB_PASSWORD="$password" -e CORE_DB_BACKUP_PASSWORD="$password" "$container" psql -q -U postgres >/dev/null < deploy/db/core-role.sql \
  || fail "the login role cannot be created"
docker exec "$container" psql -q -v ON_ERROR_STOP=1 -U postgres >/dev/null \
  -c "INSERT INTO core.users (id, name, role) VALUES (gen_random_uuid(), 'Ada', 'admin')" || fail "the User cannot be created"
export TEST_DATABASE_CONTAINER="$container" TEST_CORE_STATE_SCRIPT="$PWD/android/scripts/core-state.sh"

port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
CORE_DATABASE_URL="postgres://core:$password@$database_address/postgres" CORE_LISTEN_ADDRESS="127.0.0.1:$port" \
  CORE_RELYING_PARTY_ID=core.example.org "$core" serve > "$core_log" 2>&1 &
core_pid=$!
wait_for "the Core" curl -sf --max-time 5 "http://127.0.0.1:$port/status"

export TEST_SCENARIOS="$PWD/vertrag/two-devices.json" TEST_CORE_URL="http://127.0.0.1:$port"
# Node must also translate the enums of the generated client.
node_command=(node --experimental-transform-types --no-warnings)
export TEST_WEB_DEVICE="${node_command[*]} $PWD/web/two-devices-test/remote-device.ts" # must have no spaces in its path
if ! "${node_command[@]}" --test --test-reporter=dot web/two-devices-test/two-devices.test.ts \
  || ! (cd android && ./gradlew --no-daemon -q :logic:twoDevicesTest); then
  tail -20 "$core_log"
  fail "the test with two devices failed (see the lines above)"
fi
echo "OK"
