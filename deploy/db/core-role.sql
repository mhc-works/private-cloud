-- Login role of the Core: no superuser, no rights on tables of its own, it may only switch to core_user (ADR 0014).
-- The role of the Backup, core_backup, gets its rights in the migrations and here only its password (ADR 0018).
-- Runs as the admin after `migrate`, which creates core_user and core_backup. Running it again is harmless and sets the
-- passwords again.
\set ON_ERROR_STOP on
\getenv core_password CORE_DB_PASSWORD
\getenv backup_password CORE_DB_BACKUP_PASSWORD
-- Postgres would write a failed statement with the password to its log; switched off for this session.
SET log_min_error_statement = panic;
SET log_statement = none;
SET log_min_duration_statement = -1;
SELECT 'CREATE ROLE core LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS'
WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'core') \gexec
SELECT format('ALTER ROLE core LOGIN PASSWORD %L NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS', :'core_password') \gexec
SELECT format('GRANT CONNECT ON DATABASE %I TO core', current_database()) \gexec
GRANT core_user TO core WITH INHERIT FALSE, SET TRUE;
SELECT format('ALTER ROLE core_backup LOGIN PASSWORD %L', :'backup_password') \gexec
SELECT format('GRANT CONNECT ON DATABASE %I TO core_backup', current_database()) \gexec
