-- Login role of the Core: no superuser, no rights on tables of its own, it may only switch to core_user (ADR 0014).
-- Runs as the admin after `migrate`, which creates core_user. Running it again is harmless and sets the password again.
\set ON_ERROR_STOP on
\getenv core_password CORE_DB_PASSWORD
-- Postgres would write a failed statement with the password to its log; switched off for this session.
SET log_min_error_statement = panic;
SET log_statement = none;
SET log_min_duration_statement = -1;
SELECT 'CREATE ROLE core LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS'
WHERE NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'core') \gexec
SELECT format('ALTER ROLE core LOGIN PASSWORD %L NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS', :'core_password') \gexec
SELECT format('GRANT CONNECT ON DATABASE %I TO core', current_database()) \gexec
GRANT core_user TO core WITH INHERIT FALSE, SET TRUE;
