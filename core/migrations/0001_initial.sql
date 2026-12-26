-- The schema of the Core. Requires PostgreSQL 16 or newer (GRANT ... WITH INHERIT, SET).
--
-- Roles:
--   * Migration role: runs this file and owns the tables. The running Core never uses it.
--   * Login role of the Core: no superuser, no rights on tables. deploy/db/core-role.sql creates it after
--     `migrate` and lets it switch to core_user.
--   * core_user: the restricted role. Every transaction of the Core switches to it and names its User.
--
-- Every table enables Row-Level-Security, defines its policies and grants its rights to core_user explicitly.

DO $$
BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'core_user') THEN
    CREATE ROLE core_user NOLOGIN NOSUPERUSER NOBYPASSRLS NOCREATEDB NOCREATEROLE;
  END IF;
END
$$;

CREATE SCHEMA core;
GRANT USAGE ON SCHEMA core TO core_user;

-- The User of the current transaction. Without a User it is NULL, so no policy matches.
CREATE FUNCTION core.current_user_id() RETURNS uuid
  LANGUAGE sql STABLE
  AS $$ SELECT nullif(current_setting('core.user_id', true), '')::uuid $$;

-- The name is unique, because the Admin names a User by it (`recovery-code <name>`).
CREATE TABLE core.users (
  id         uuid PRIMARY KEY,
  name       text NOT NULL UNIQUE CHECK (char_length(name) BETWEEN 1 AND 64),
  role       text NOT NULL CHECK (role IN ('admin', 'user')),
  created_at timestamptz NOT NULL DEFAULT now()
);
ALTER TABLE core.users ENABLE ROW LEVEL SECURITY;
CREATE POLICY users_read_own ON core.users FOR SELECT TO core_user USING (id = core.current_user_id());
GRANT SELECT, INSERT ON core.users TO core_user;

-- The Setup is completed as soon as this table holds its single row. The primary key allows only one, so the
-- database decides who the first User is. The row is written before the User, hence the deferred reference.
CREATE TABLE core.setup (
  single_row    boolean PRIMARY KEY DEFAULT true CHECK (single_row),
  first_user_id uuid NOT NULL REFERENCES core.users (id) DEFERRABLE INITIALLY DEFERRED,
  completed_at  timestamptz NOT NULL DEFAULT now()
);
ALTER TABLE core.setup ENABLE ROW LEVEL SECURITY;
-- Readable without a User: the public status reports whether the Setup is completed.
CREATE POLICY setup_read ON core.setup FOR SELECT TO core_user USING (true);
CREATE POLICY setup_complete ON core.setup FOR INSERT TO core_user
  WITH CHECK (first_user_id = core.current_user_id());
GRANT SELECT, INSERT ON core.setup TO core_user;

-- The Core can create only the User whom the Setup names, and only as Admin.
CREATE POLICY users_create_first ON core.users FOR INSERT TO core_user
  WITH CHECK (id = core.current_user_id() AND role = 'admin' AND id IN (SELECT first_user_id FROM core.setup));

-- The one valid Setup Code, only as SHA-256. Only the owner of the tables creates it, with the command `setup-code`. The
-- Core can check it and use it up, but has no right to create or change one, so no endpoint can issue a code.
CREATE TABLE core.setup_code (
  single_row boolean PRIMARY KEY DEFAULT true CHECK (single_row),
  code_hash  bytea NOT NULL,
  expires_at timestamptz NOT NULL
);
ALTER TABLE core.setup_code ENABLE ROW LEVEL SECURITY;
CREATE POLICY setup_code_use ON core.setup_code FOR ALL TO core_user USING (true) WITH CHECK (false);
GRANT SELECT, DELETE ON core.setup_code TO core_user;

-- `credential` is the `Credential` of webauthn-rs-core as JSON: public key, counter and flags, no secret.
CREATE TABLE core.passkeys (
  credential_id bytea PRIMARY KEY,
  user_id       uuid NOT NULL REFERENCES core.users (id) ON DELETE CASCADE,
  credential    jsonb NOT NULL,
  created_at    timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX passkeys_user_id ON core.passkeys (user_id);
ALTER TABLE core.passkeys ENABLE ROW LEVEL SECURITY;
CREATE POLICY passkeys_own ON core.passkeys FOR ALL TO core_user USING (user_id = core.current_user_id());
-- A recovery deletes the old passkeys.
GRANT SELECT, INSERT, DELETE ON core.passkeys TO core_user;
-- A sign-in locks the passkey and stores its new counter.
GRANT UPDATE (credential) ON core.passkeys TO core_user;

-- The token exists only as SHA-256; the device receives it once.
CREATE TABLE core.sessions (
  id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
  user_id      uuid NOT NULL REFERENCES core.users (id) ON DELETE CASCADE,
  token_hash   bytea NOT NULL UNIQUE,
  device_name  text CHECK (char_length(device_name) BETWEEN 1 AND 64),
  created_at   timestamptz NOT NULL DEFAULT now(),
  last_used_at timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX sessions_user_id ON core.sessions (user_id);
ALTER TABLE core.sessions ENABLE ROW LEVEL SECURITY;

-- The only place that says when a Session expires.
CREATE FUNCTION core.is_session_expired(last_used_at timestamptz) RETURNS boolean
  LANGUAGE sql STABLE
  AS $$ SELECT last_used_at <= now() - interval '90 days' $$;

CREATE POLICY sessions_own ON core.sessions FOR ALL TO core_user
  USING (user_id = core.current_user_id() AND NOT core.is_session_expired(last_used_at));
-- `DELETE` without a condition, as in a recovery, also reaches expired Sessions. With a condition it reads the rows, so
-- the policy above hides them.
CREATE POLICY sessions_delete_own ON core.sessions FOR DELETE TO core_user USING (user_id = core.current_user_id());
-- No UPDATE: only core.use_session writes the last use.
GRANT SELECT, INSERT, DELETE ON core.sessions TO core_user;

-- Finds the valid Session of a token hash and writes its last use, at most once a minute. Before this check the User is
-- unknown, and the policy shows no Session without a User. The function therefore runs with the rights of its owner, the
-- migration role, and returns only what belongs to the given hash. The fixed search_path prevents that a caller
-- substitutes objects.
CREATE FUNCTION core.use_session(searched_token_hash bytea) RETURNS TABLE (session_id uuid, user_id uuid)
  LANGUAGE sql VOLATILE SECURITY DEFINER
  SET search_path = pg_catalog, pg_temp
  AS $$
    WITH valid_session AS (
      SELECT sessions.id, sessions.user_id FROM core.sessions
       WHERE sessions.token_hash = searched_token_hash AND NOT core.is_session_expired(sessions.last_used_at)
    ), recorded_use AS (
      UPDATE core.sessions SET last_used_at = now()
       WHERE sessions.id IN (SELECT valid_session.id FROM valid_session)
         AND sessions.last_used_at <= now() - interval '1 minute'
    )
    SELECT valid_session.id, valid_session.user_id FROM valid_session
  $$;
REVOKE ALL ON FUNCTION core.use_session(bytea) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION core.use_session(bytea) TO core_user;

-- Deletes the expired Sessions of all Users. It needs the rights of its owner, because the Core sees only the Sessions of
-- one User at a time. It takes no arguments, so it can never end a valid Session.
CREATE FUNCTION core.delete_expired_sessions() RETURNS void
  LANGUAGE sql VOLATILE SECURITY DEFINER
  SET search_path = pg_catalog, pg_temp
  AS $$ DELETE FROM core.sessions WHERE core.is_session_expired(sessions.last_used_at) $$;
REVOKE ALL ON FUNCTION core.delete_expired_sessions() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION core.delete_expired_sessions() TO core_user;

-- At most one Recovery Code per User, only as SHA-256. Only the owner of the tables creates
-- it, with the command `recovery-code`; the Core can only use it up, as with the Setup Code.
CREATE TABLE core.recovery_codes (
  user_id    uuid PRIMARY KEY REFERENCES core.users (id) ON DELETE CASCADE,
  code_hash  bytea NOT NULL UNIQUE,
  expires_at timestamptz NOT NULL
);
ALTER TABLE core.recovery_codes ENABLE ROW LEVEL SECURITY;
CREATE POLICY recovery_codes_own ON core.recovery_codes FOR ALL TO core_user
  USING (user_id = core.current_user_id()) WITH CHECK (false);
GRANT SELECT, DELETE ON core.recovery_codes TO core_user;

-- The User to whom a valid Recovery Code belongs. Runs before the User is known, for the same reason and with the same
-- protection as core.use_session.
CREATE FUNCTION core.find_recovery(searched_code_hash bytea) RETURNS TABLE (user_id uuid, user_name text)
  LANGUAGE sql STABLE SECURITY DEFINER
  SET search_path = pg_catalog, pg_temp
  AS $$
    SELECT users.id, users.name FROM core.recovery_codes JOIN core.users ON users.id = recovery_codes.user_id
     WHERE recovery_codes.code_hash = searched_code_hash AND recovery_codes.expires_at > now()
  $$;
REVOKE ALL ON FUNCTION core.find_recovery(bytea) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION core.find_recovery(bytea) TO core_user;
