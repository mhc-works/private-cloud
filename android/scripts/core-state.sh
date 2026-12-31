#!/usr/bin/env bash
# The database of the Core in the tests of two-devices-test.sh. Needs TEST_DATABASE_CONTAINER.
# Usage: core-state.sh save | restore | check-passed | sign-in <token>
#   restore       what the command `restore` leaves behind (core/src/backup/restore.rs): the rows as they were at `save`, no
#                 Session, another state of the data
#   check-passed  fails unless the last change number is higher than before the last `restore`
#   sign-in       passkeys need a device, so the Session is written directly
set -euo pipefail
readonly SAVED_STATE=/tmp/saved-core-state.sql # in the container

sql() { docker exec -i "$TEST_DATABASE_CONTAINER" psql --quiet --username=postgres --set=ON_ERROR_STOP=1 --single-transaction "$@"; }

case "$1" in
  save)
    docker exec "$TEST_DATABASE_CONTAINER" \
      pg_dump --username=postgres --data-only --schema=core --disable-triggers --file="$SAVED_STATE"
    ;;
  restore)
    sql <<SQL
DROP TABLE IF EXISTS public.before_restore;
CREATE TABLE public.before_restore AS SELECT last_change FROM core.change_counters;
DO \$\$ BEGIN
  EXECUTE (SELECT 'TRUNCATE ' || string_agg(format('%I.%I', schemaname, tablename), ', ') FROM pg_tables WHERE schemaname = 'core');
END \$\$;
\i $SAVED_STATE
DELETE FROM core.sessions;
UPDATE core.data_state SET id = gen_random_uuid();
SQL
    ;;
  check-passed)
    sql <<'SQL'
DO $$ BEGIN
  ASSERT (SELECT last_change FROM core.change_counters) > (SELECT last_change FROM public.before_restore),
    'the change number of the Core is not higher than before the restore';
END $$;
SQL
    ;;
  sign-in)
    sql --set=token="$2" <<< "INSERT INTO core.sessions (user_id, token_hash) SELECT id, sha256(:'token'::bytea) FROM core.users;"
    ;;
  *) echo "ERROR: unknown command $1" >&2; exit 1 ;;
esac
