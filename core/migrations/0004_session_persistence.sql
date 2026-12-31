-- A Session on a device that the User does not keep, such as a browser on a foreign computer, ends sooner. The Android App
-- that is published does not send the choice, so without one a Session is persistent.
ALTER TABLE core.sessions ADD COLUMN is_persistent boolean NOT NULL DEFAULT true;

-- The only place that says when a Session expires. It replaces the function that knew only one kind.
CREATE FUNCTION core.is_session_expired(last_used_at timestamptz, is_persistent boolean) RETURNS boolean
  LANGUAGE sql STABLE
  AS $$ SELECT last_used_at <= now() - CASE WHEN is_persistent THEN interval '90 days' ELSE interval '24 hours' END $$;

ALTER POLICY sessions_own ON core.sessions
  USING (user_id = core.current_user_id() AND NOT core.is_session_expired(last_used_at, is_persistent));

-- Both functions keep their rights and what 0001_initial.sql says about them.
CREATE OR REPLACE FUNCTION core.use_session(searched_token_hash bytea) RETURNS TABLE (session_id uuid, user_id uuid)
  LANGUAGE sql VOLATILE SECURITY DEFINER
  SET search_path = pg_catalog, pg_temp
  AS $$
    WITH valid_session AS (
      SELECT sessions.id, sessions.user_id FROM core.sessions
       WHERE sessions.token_hash = searched_token_hash
         AND NOT core.is_session_expired(sessions.last_used_at, sessions.is_persistent)
    ), recorded_use AS (
      UPDATE core.sessions SET last_used_at = now()
       WHERE sessions.id IN (SELECT valid_session.id FROM valid_session)
         AND sessions.last_used_at <= now() - interval '1 minute'
    )
    SELECT valid_session.id, valid_session.user_id FROM valid_session
  $$;

CREATE OR REPLACE FUNCTION core.delete_expired_sessions() RETURNS void
  LANGUAGE sql VOLATILE SECURITY DEFINER
  SET search_path = pg_catalog, pg_temp
  AS $$ DELETE FROM core.sessions WHERE core.is_session_expired(sessions.last_used_at, sessions.is_persistent) $$;

DROP FUNCTION core.is_session_expired(timestamptz);
