//! The content of a Backup: a complete dump of the database, and how many rows each table had.

use std::collections::BTreeMap;
use std::path::Path;
use std::str::FromStr;

use sqlx::postgres::{PgConnectOptions, PgConnection};
use sqlx::{AssertSqlSafe, Connection, PgPool};
use tokio::process::Command;
use url::Url;

use super::BackupError;
use super::program::{self, LONG_TIMEOUT};
use crate::database::{self, DatabaseError};
use crate::passkey::InvalidValue;

/// A fixed place, because restic remembers the path. `write` creates it anew.
pub const DIRECTORY: &str = "/var/lib/private-cloud-backup/dump";
const DUMP_FILE_NAME: &str = "core.dump";
const ROW_COUNTS_FILE_NAME: &str = "row-counts.json";

type RowCounts = BTreeMap<String, i64>;

/// A database and the access to it.
#[derive(Clone)]
pub struct PostgresServer {
    /// Also the directory of a socket
    pub host: String,
    pub port: u16,
    pub user: String,
    pub password: String,
    pub database: String,
}

impl PostgresServer {
    pub const DEFAULT_PORT: u16 = 5432;

    pub fn with_database(&self, database: String) -> Self {
        Self {
            database,
            ..self.clone()
        }
    }

    pub fn options(&self) -> PgConnectOptions {
        PgConnectOptions::new()
            .host(&self.host)
            .port(self.port)
            .username(&self.user)
            .password(&self.password)
            .database(&self.database)
    }

    pub async fn connect(&self) -> Result<PgConnection, DatabaseError> {
        database::connect_as_owner(&self.options()).await
    }

    /// The tools of Postgres take the access from their environment: `ps` shows arguments, and with them the password.
    fn tool(&self, name: &str) -> Command {
        let mut command = program::command(name);
        command
            .env("PGHOST", &self.host)
            .env("PGPORT", self.port.to_string())
            .env("PGUSER", &self.user)
            .env("PGPASSWORD", &self.password)
            .env("PGDATABASE", &self.database);
        command
    }
}

/// From a URL whose parts need no encoding: `deploy.sh` allows only letters and digits in a password.
impl FromStr for PostgresServer {
    type Err = InvalidValue;

    fn from_str(text: &str) -> Result<Self, InvalidValue> {
        let url = Url::parse(text).map_err(|_| InvalidValue)?;
        let server = Self {
            host: url.host_str().unwrap_or_default().to_owned(),
            port: url.port().unwrap_or(Self::DEFAULT_PORT),
            user: url.username().to_owned(),
            password: url.password().unwrap_or_default().to_owned(),
            database: url.path().trim_start_matches('/').to_owned(),
        };
        let is_plain = |part: &String| {
            let mut characters = part.chars();
            !part.is_empty()
                && characters
                    .all(|character| character.is_ascii_alphanumeric() || "._-".contains(character))
        };
        let is_valid = [
            &server.host,
            &server.user,
            &server.password,
            &server.database,
        ]
        .into_iter()
        .all(is_plain);
        is_valid.then_some(server).ok_or(InvalidValue)
    }
}

/// Loads the files of `write` into an empty database and checks that every row is there.
pub async fn load(files: &Path, server: &PostgresServer) -> Result<(), BackupError> {
    let mut restore = server.tool("pg_restore");
    restore
        .args([
            "--exit-on-error",
            "--single-transaction",
            "--no-owner",
            "--no-password",
            "--dbname",
            &server.database,
        ])
        .arg(files.join(DUMP_FILE_NAME));
    if !program::run(&mut restore, "", LONG_TIMEOUT)
        .await
        .is_success()
    {
        return Err(BackupError::NotRestorable);
    }
    let expected = std::fs::read(files.join(ROW_COUNTS_FILE_NAME))
        .ok()
        .and_then(|json| serde_json::from_slice::<RowCounts>(&json).ok());
    let mut connection = server
        .connect()
        .await
        .map_err(|_| BackupError::NotRestorable)?;
    let restored = count_rows(&mut connection).await.ok();
    if expected.is_none() || restored != expected {
        return Err(BackupError::NotRestorable);
    }
    Ok(())
}

/// The bytes of the files that `write` left.
pub fn size() -> std::io::Result<u64> {
    std::fs::read_dir(DIRECTORY)?
        .map(|entry| Ok(entry?.metadata()?.len()))
        .sum()
}

/// Writes the dump and the row counts of the same moment, and reads the dump once completely.
pub async fn write(pool: &PgPool, server: &PostgresServer) -> Result<(), BackupError> {
    let directory = Path::new(DIRECTORY);
    create_empty_directory(directory).map_err(|_| BackupError::DumpFailed)?;
    let mut connection = pool.acquire().await.map_err(|_| BackupError::DumpFailed)?;
    let row_counts = write_dump(&mut connection, server, &directory.join(DUMP_FILE_NAME))
        .await
        .ok_or(BackupError::DumpFailed)?;
    let row_counts = serde_json::to_vec(&row_counts).map_err(|_| BackupError::DumpFailed)?;
    std::fs::write(directory.join(ROW_COUNTS_FILE_NAME), row_counts)
        .map_err(|_| BackupError::DumpFailed)
}

async fn write_dump(
    connection: &mut PgConnection,
    server: &PostgresServer,
    dump_file_path: &Path,
) -> Option<RowCounts> {
    let mut transaction = connection
        .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .await
        .ok()?;
    let snapshot: String = sqlx::query_scalar("SELECT pg_export_snapshot()")
        .fetch_one(&mut *transaction)
        .await
        .ok()?;
    let row_counts = count_rows(&mut transaction).await.ok()?;
    // Not compressed: restic compresses, and finds what stayed the same since the last Backup only without compression.
    let mut dump = server.tool("pg_dump");
    dump.args(["--format=custom", "--compress=0", "--no-password"])
        .arg(format!("--snapshot={snapshot}"))
        .arg("--file")
        .arg(dump_file_path);
    let is_dumped = program::run(&mut dump, "", LONG_TIMEOUT).await.is_success();
    (is_dumped && is_readable(dump_file_path).await).then_some(row_counts)
}

async fn is_readable(dump_file_path: &Path) -> bool {
    let mut check = program::command("pg_restore");
    check.arg("--file=/dev/null").arg(dump_file_path);
    program::run(&mut check, "", LONG_TIMEOUT)
        .await
        .is_success()
}

async fn count_rows(connection: &mut PgConnection) -> Result<RowCounts, sqlx::Error> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT format('%I.%I', nspname, relname) FROM pg_class JOIN pg_namespace ON pg_namespace.oid = relnamespace
          WHERE relkind = 'r' AND nspname <> 'information_schema' AND nspname !~ '^pg_'",
    )
    .fetch_all(&mut *connection)
    .await?;
    let mut row_counts = RowCounts::new();
    for table in tables {
        let count = sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
            .fetch_one(&mut *connection)
            .await?;
        row_counts.insert(table, count);
    }
    Ok(row_counts)
}

pub fn create_empty_directory(directory: &Path) -> std::io::Result<()> {
    remove_directory(directory)?;
    std::fs::create_dir_all(directory)
}

pub fn remove_directory(directory: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(directory) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}
