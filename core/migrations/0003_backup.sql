-- The Backup (ADR 0018): its settings, its secrets, its state, and the ID of the state of the data.
--
-- The Core sets what the Admin chooses. A service of its own, with the role core_backup, does the work.

-- Reads everything, because the Backup is a dump of the whole database, and writes only state and result of the Backup.
-- deploy/db/core-role.sql lets it log in.
DO $$
BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'core_backup') THEN
    CREATE ROLE core_backup NOLOGIN NOSUPERUSER BYPASSRLS NOCREATEDB NOCREATEROLE;
  END IF;
END
$$;
GRANT pg_read_all_data TO core_backup;

CREATE FUNCTION core.is_admin() RETURNS boolean
  LANGUAGE sql STABLE
  AS $$ SELECT EXISTS (SELECT FROM core.users WHERE id = core.current_user_id() AND role = 'admin') $$;

-- The service puts these values into the configuration of other programs. The checks hold for it too, whoever wrote them.
CREATE TABLE core.backup_settings (
  single_row       boolean PRIMARY KEY DEFAULT true CHECK (single_row),
  enabled          boolean NOT NULL DEFAULT false,
  run_interval     text NOT NULL DEFAULT 'daily'
                   CHECK (run_interval IN ('every_6_hours', 'every_12_hours', 'daily', 'weekly')),
  start_time       text NOT NULL DEFAULT '01:00' CHECK (start_time ~ '^([01][0-9]|2[0-3]):[0-5][0-9]$'),
  time_zone        text NOT NULL DEFAULT 'UTC',
  keep_days        integer NOT NULL DEFAULT 7 CHECK (keep_days BETWEEN 1 AND 366),
  keep_weeks       integer NOT NULL DEFAULT 4 CHECK (keep_weeks BETWEEN 0 AND 520),
  keep_months      integer NOT NULL DEFAULT 6 CHECK (keep_months BETWEEN 0 AND 120),
  disk_enabled     boolean NOT NULL DEFAULT false,
  s3_enabled       boolean NOT NULL DEFAULT false,
  s3_endpoint      text CHECK (s3_endpoint ~ '^https://[A-Za-z0-9.-]{1,253}(:[0-9]{1,5})?$'),
  s3_region        text CHECK (s3_region ~ '^[A-Za-z0-9-]{1,64}$'),
  s3_bucket        text CHECK (s3_bucket ~ '^[A-Za-z0-9][A-Za-z0-9.-]{2,62}$'),
  s3_folder        text CHECK (s3_folder ~ '^[A-Za-z0-9_-][A-Za-z0-9._-]{0,63}(/[A-Za-z0-9_-][A-Za-z0-9._-]{0,63}){0,3}$'),
  s3_access_key_id text CHECK (s3_access_key_id ~ '^[A-Za-z0-9._+/=-]{1,255}$'),
  CHECK (num_nulls(s3_endpoint, s3_region, s3_bucket, s3_folder, s3_access_key_id) IN (0, 5)),
  CHECK (NOT s3_enabled OR s3_endpoint IS NOT NULL)
);
ALTER TABLE core.backup_settings ENABLE ROW LEVEL SECURITY;
CREATE POLICY backup_settings_admin ON core.backup_settings FOR ALL TO core_user USING (core.is_admin());
GRANT SELECT, UPDATE (enabled, run_interval, start_time, time_zone, keep_days, keep_weeks, keep_months, disk_enabled,
  s3_enabled, s3_endpoint, s3_region, s3_bucket, s3_folder, s3_access_key_id) ON core.backup_settings TO core_user;
INSERT INTO core.backup_settings DEFAULT VALUES;

-- The Core can set a secret but never read one again: it is reachable from the internet. The service reads them.
CREATE TABLE core.backup_secrets (
  single_row           boolean PRIMARY KEY DEFAULT true CHECK (single_row),
  password             text,
  -- The first Backup encrypts with the password. After that it stays.
  password_in_use      boolean NOT NULL DEFAULT false CHECK (NOT password_in_use OR password IS NOT NULL),
  password_state       text NOT NULL GENERATED ALWAYS AS (
    CASE WHEN password IS NULL THEN 'missing' WHEN password_in_use THEN 'in_use' ELSE 'confirmed' END
  ) STORED,
  -- Shown to the Admin, who has not confirmed yet that it is stored.
  pending_password     text,
  pending_password_id  uuid,
  pending_since        timestamptz,
  s3_secret_access_key text CHECK (s3_secret_access_key ~ '^[!-~]{1,255}$')
);
ALTER TABLE core.backup_secrets ENABLE ROW LEVEL SECURITY;
CREATE POLICY backup_secrets_admin ON core.backup_secrets FOR ALL TO core_user USING (core.is_admin());
GRANT SELECT (password_state) ON core.backup_secrets TO core_user;
GRANT UPDATE (pending_password, pending_password_id, pending_since, s3_secret_access_key) ON core.backup_secrets TO core_user;
GRANT UPDATE (password_in_use) ON core.backup_secrets TO core_backup;
INSERT INTO core.backup_secrets DEFAULT VALUES;

-- Makes the shown password the password of the Backup; false if it is another one, too old, or a Backup already uses the
-- current one. It needs the rights of its owner, because the Core cannot read the password that it moves.
CREATE FUNCTION core.confirm_backup_password(confirmed_id uuid) RETURNS boolean
  LANGUAGE sql VOLATILE SECURITY DEFINER
  SET search_path = pg_catalog, pg_temp
  AS $$
    WITH confirmed AS (
      UPDATE core.backup_secrets
         SET password = pending_password, pending_password = NULL, pending_password_id = NULL, pending_since = NULL
       WHERE pending_password_id = confirmed_id AND pending_since > now() - interval '15 minutes'
         AND NOT password_in_use AND core.is_admin()
      RETURNING 1
    )
    SELECT EXISTS (SELECT FROM confirmed)
  $$;
REVOKE ALL ON FUNCTION core.confirm_backup_password(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION core.confirm_backup_password(uuid) TO core_user;

-- What the Core asks of the service, and what the service reports. A run is pending if it was requested after the last
-- start, and it goes on until it is finished.
CREATE TABLE core.backup_state (
  single_row              boolean PRIMARY KEY DEFAULT true CHECK (single_row),
  disk_configured         boolean NOT NULL DEFAULT false,
  run_requested_at        timestamptz,
  run_started_at          timestamptz,
  run_finished_at         timestamptz,
  s3_check_requested_at   timestamptz,
  -- The request that the result below answers. After a change of the provider it is an older one.
  s3_checked_request      timestamptz,
  s3_check_error          text,
  s3_keeps_versions       boolean,
  s3_key_deletes_versions boolean
);
ALTER TABLE core.backup_state ENABLE ROW LEVEL SECURITY;
CREATE POLICY backup_state_admin ON core.backup_state FOR ALL TO core_user USING (core.is_admin());
GRANT SELECT, UPDATE (run_requested_at, s3_check_requested_at) ON core.backup_state TO core_user;
GRANT UPDATE ON core.backup_state TO core_backup;
INSERT INTO core.backup_state DEFAULT VALUES;

-- The last result per target. An error stays until the next run or trial restore of this target succeeds.
CREATE TABLE core.backup_targets (
  target                text PRIMARY KEY CHECK (target IN ('disk', 's3')),
  last_run_at           timestamptz,
  last_success_at       timestamptz,
  error                 text,
  last_trial_at         timestamptz,
  last_trial_success_at timestamptz,
  trial_error           text
);
ALTER TABLE core.backup_targets ENABLE ROW LEVEL SECURITY;
CREATE POLICY backup_targets_admin ON core.backup_targets FOR ALL TO core_user USING (core.is_admin());
-- The Core empties the row of a provider that the Admin replaced.
GRANT SELECT, UPDATE (last_run_at, last_success_at, error, last_trial_at, last_trial_success_at, trial_error)
  ON core.backup_targets TO core_user;
GRANT UPDATE ON core.backup_targets TO core_backup;
INSERT INTO core.backup_targets (target) VALUES ('disk'), ('s3');

-- The last time up to `moment` at which a run was planned. A weekly run is on Sunday.
CREATE FUNCTION core.last_planned_backup(moment timestamptz, run_interval text, start_time text, time_zone text)
  RETURNS timestamptz
  LANGUAGE sql STABLE
  AS $$
    SELECT max(planned) FROM (
      SELECT (day + start_time::time + make_interval(hours => hour)) AT TIME ZONE time_zone AS planned
        FROM generate_series(date_trunc('day', moment AT TIME ZONE time_zone) - interval '7 days',
                             date_trunc('day', moment AT TIME ZONE time_zone), interval '1 day') AS day,
             generate_series(0, 23, CASE run_interval WHEN 'every_6_hours' THEN 6 WHEN 'every_12_hours' THEN 12 ELSE 24 END)
               AS hour
       WHERE run_interval <> 'weekly' OR extract(isodow FROM day) = 7
    ) WHERE planned <= moment
  $$;

-- Names the state of the data. Every restore changes it: the change numbers of an older state can catch up with those that
-- a device remembers, so the numbers alone do not show it (ADR 0018).
CREATE TABLE core.data_state (
  single_row boolean PRIMARY KEY DEFAULT true CHECK (single_row),
  id         uuid NOT NULL DEFAULT gen_random_uuid()
);
ALTER TABLE core.data_state ENABLE ROW LEVEL SECURITY;
CREATE POLICY data_state_read ON core.data_state FOR SELECT TO core_user USING (true);
GRANT SELECT ON core.data_state TO core_user;
INSERT INTO core.data_state DEFAULT VALUES;
