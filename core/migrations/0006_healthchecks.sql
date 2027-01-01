-- The address at Healthchecks (ADR 0018). Whoever knows it can report a good Backup, so it is a secret like the key of the
-- provider: the Core sets or removes it and learns only whether there is one. The service reads it.
ALTER TABLE core.backup_secrets
  -- The service puts it into the configuration of curl: only https, a host, a port and a path.
  ADD COLUMN healthchecks_url text
    CHECK (healthchecks_url ~ '^https://[A-Za-z0-9.-]{1,253}(:[0-9]{1,5})?(/[A-Za-z0-9._~/-]*)?$'
           AND length(healthchecks_url) <= 500),
  ADD COLUMN healthchecks_set boolean NOT NULL GENERATED ALWAYS AS (healthchecks_url IS NOT NULL) STORED;
GRANT SELECT (healthchecks_set), UPDATE (healthchecks_url) ON core.backup_secrets TO core_user;
