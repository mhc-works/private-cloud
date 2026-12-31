//! The command `restore`: brings the Core back from a Backup. It works in a second database and exchanges the two only at the
//! end, so a wrong password or a damaged Backup leaves the current one as it is.

use std::io::{IsTerminal, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use sqlx::postgres::PgConnection;
use sqlx::{AssertSqlSafe, Connection, Executor};

use super::BackupError;
use super::dump::{self, PostgresServer};
use super::repository::{DiskFolder, NEWEST, Repository, StoredBackup};
use super::s3::S3Access;
use crate::database::{self, DatabaseError};

const DIRECTORY: &str = "/var/lib/private-cloud-backup/restore";
/// Per connection of the Core
const DISCONNECT_TIMEOUT_MILLISECONDS: i64 = 10_000;
const MAINTENANCE_DATABASE: &str = "postgres";
/// What the Admin types to replace the Users of the Core.
const REPLACE: &str = "REPLACE";

/// Nobody who lost access since the Backup gets it back through an old Session or code. The devices see from the new ID that
/// they must fetch everything again. The dump is from the middle of a run, which is over
/// now and used the password.
const FINISH: &str = "DELETE FROM core.sessions;
DELETE FROM core.setup_code;
DELETE FROM core.recovery_codes;
UPDATE core.data_state SET id = gen_random_uuid();
UPDATE core.backup_secrets SET password_in_use = password IS NOT NULL;
UPDATE core.backup_state SET run_requested_at = NULL, run_finished_at = now(),
  disk_requested_at = NULL, disk_answered_request = NULL";

#[derive(Debug, thiserror::Error)]
pub enum RestoreError {
    #[error(transparent)]
    Backup(#[from] BackupError),
    #[error(transparent)]
    Database(#[from] DatabaseError),
    #[error("the input is missing or not one of the choices")]
    Input,
    #[error("the target holds no Backup")]
    NoBackup,
    #[error("the Core has Users, and nobody confirmed that they are replaced")]
    UsersExist,
    #[error("the Backup comes from a newer version of the Core")]
    BackupTooNew,
}

impl RestoreError {
    /// Fixed identifier for the log.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Backup(error) => error.kind(),
            Self::Database(error) => error.kind(),
            Self::Input => "restore_input",
            Self::NoBackup => "no_backup",
            Self::UsersExist => "users_exist",
            Self::BackupTooNew => "backup_too_new",
        }
    }
}

impl From<sqlx::Error> for RestoreError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error.into())
    }
}

/// `core` is the database of the Core, with the role that owns the tables.
pub async fn run(core: &PostgresServer, disk: Option<&DiskFolder>) -> Result<(), RestoreError> {
    // An attempt that broke off during the exchange leaves the database closed.
    let mut maintenance = core
        .with_database(MAINTENANCE_DATABASE.to_owned())
        .connect()
        .await?;
    allow_connections(&mut maintenance, core, true).await?;
    let has_users: bool = sqlx::query_scalar("SELECT EXISTS (SELECT FROM core.users)")
        .fetch_one(&mut core.connect().await?)
        .await?;
    let repository = ask_for_repository(disk)?;
    let stored_backups = repository.stored_backups().await?;
    let backup_id = choose(&stored_backups)?;
    if has_users {
        println!("The Core has Users already. Their data since this Backup will be lost for good.");
        if ask(&format!("Type {REPLACE} to replace everything: "))? != REPLACE {
            return Err(RestoreError::UsersExist);
        }
    }

    println!("Restoring. This can take some minutes.");
    let directory = Path::new(DIRECTORY);
    dump::create_empty_directory(directory).map_err(|_| BackupError::NotRestorable)?;
    let result = async {
        let files = repository.restore(backup_id, directory).await?;
        replace_database(&mut maintenance, core, &files).await
    }
    .await;
    let _ = dump::remove_directory(directory);
    result?;
    println!(
        "The Backup is restored. All Sessions are ended: every User signs in again with the passkey.\n\
         Passkeys that were deleted after this Backup are valid again. If somebody lost a device since then, issue a \
         Recovery Code for this User now: it ends all previous passkeys."
    );
    Ok(())
}

/// `maintenance` is connected to another database: nobody can be connected to the ones that change their names.
async fn replace_database(
    maintenance: &mut PgConnection,
    core: &PostgresServer,
    files: &Path,
) -> Result<(), RestoreError> {
    let restored = core.with_database(format!("{}_restored", core.database));
    let replaced = core.with_database(format!("{}_replaced", core.database));
    // Left over from an attempt that broke off
    drop_database(maintenance, &restored).await?;
    drop_database(maintenance, &replaced).await?;
    execute(
        maintenance,
        format!(
            r#"CREATE DATABASE "{}" TEMPLATE template0"#,
            restored.database
        ),
    )
    .await?;

    if let Err(error) = fill(&restored, files).await {
        drop_database(maintenance, &restored).await?;
        return Err(error);
    }
    exchange(maintenance, core, &restored, &replaced).await?;
    drop_database(maintenance, &replaced).await
}

async fn fill(restored: &PostgresServer, files: &Path) -> Result<(), RestoreError> {
    dump::load(files, restored).await?;
    let mut connection = restored.connect().await?;
    let version: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
        .fetch_one(&mut connection)
        .await?;
    if version > database::newest_migration() {
        return Err(RestoreError::BackupTooNew);
    }
    database::migrate(&restored.options()).await?;
    connection.execute(sqlx::raw_sql(FINISH)).await?;
    Ok(connection.close().await?)
}

/// The running Core notices only that its connections end. It takes new ones by itself.
async fn exchange(
    maintenance: &mut PgConnection,
    core: &PostgresServer,
    restored: &PostgresServer,
    replaced: &PostgresServer,
) -> Result<(), RestoreError> {
    let current_name = &core.database;
    allow_connections(maintenance, core, false).await?;
    let exchanged = async {
        // Waits until the connections have ended.
        sqlx::query(
            "SELECT pg_terminate_backend(pid, $2) FROM pg_stat_activity WHERE datname = $1",
        )
        .bind(current_name)
        .bind(DISCONNECT_TIMEOUT_MILLISECONDS)
        .execute(&mut *maintenance)
        .await?;
        let mut transaction = maintenance.begin().await?;
        for (from, to) in [(core, replaced), (restored, core)] {
            let rename = format!(
                r#"ALTER DATABASE "{}" RENAME TO "{}""#,
                from.database, to.database
            );
            transaction.execute(AssertSqlSafe(rename)).await?;
        }
        transaction.commit().await
    }
    .await;
    if exchanged.is_err() {
        allow_connections(maintenance, core, true).await?;
    }
    Ok(exchanged?)
}

async fn allow_connections(
    maintenance: &mut PgConnection,
    server: &PostgresServer,
    is_allowed: bool,
) -> Result<(), RestoreError> {
    let name = &server.database;
    execute(
        maintenance,
        format!(r#"ALTER DATABASE "{name}" ALLOW_CONNECTIONS {is_allowed}"#),
    )
    .await
}

async fn drop_database(
    maintenance: &mut PgConnection,
    server: &PostgresServer,
) -> Result<(), RestoreError> {
    let name = &server.database;
    execute(
        maintenance,
        format!(r#"DROP DATABASE IF EXISTS "{name}" WITH (FORCE)"#),
    )
    .await
}

async fn execute(connection: &mut PgConnection, sql: String) -> Result<(), RestoreError> {
    connection.execute(AssertSqlSafe(sql)).await?;
    Ok(())
}

fn ask_for_repository(disk: Option<&DiskFolder>) -> Result<Repository, RestoreError> {
    println!("Restore from:\n  1  the USB disk\n  2  the S3 provider");
    match ask("Number: ")?.as_str() {
        "1" => {
            let disk = disk.ok_or(BackupError::DiskMissing)?;
            disk.check()?;
            Ok(Repository::on_disk(disk, &ask_for_password()?)?)
        }
        "2" => {
            let access = S3Access {
                endpoint: ask("Address of the provider, such as https://s3.example.com: ")?,
                region: ask("Region: ")?,
                bucket: ask("Bucket: ")?,
                folder: ask("Folder: ")?,
                access_key_id: ask("Key ID: ")?,
                secret_access_key: ask_secretly("Secret key (stays hidden): ")?,
            };
            if !access.endpoint.starts_with("https://") {
                return Err(RestoreError::Input);
            }
            Ok(Repository::at_provider(&access, &ask_for_password()?))
        }
        _ => Err(RestoreError::Input),
    }
}

fn ask_for_password() -> Result<String, RestoreError> {
    ask_secretly("Password of the Backup (stays hidden): ")
}

/// Newest first. Enter takes the newest.
fn choose(stored_backups: &[StoredBackup]) -> Result<&str, RestoreError> {
    if stored_backups.is_empty() {
        return Err(RestoreError::NoBackup);
    }
    println!("Backups:");
    for (index, backup) in stored_backups.iter().rev().enumerate() {
        println!("  {}  {}", index + 1, backup.time_text());
    }
    let answer = ask("Number (Enter: the newest): ")?;
    if answer.is_empty() {
        return Ok(stored_backups.last().map_or(NEWEST, |backup| &backup.id));
    }
    answer
        .parse::<usize>()
        .ok()
        .and_then(|number| number.checked_sub(1))
        .and_then(|index| stored_backups.iter().rev().nth(index))
        .map(|backup| backup.id.as_str())
        .ok_or(RestoreError::Input)
}

fn ask(question: &str) -> Result<String, RestoreError> {
    print!("{question}");
    let mut answer = String::new();
    std::io::stdout().flush().map_err(|_| RestoreError::Input)?;
    match std::io::stdin().read_line(&mut answer) {
        Ok(length) if length > 0 => Ok(answer.trim().to_owned()),
        _ => Err(RestoreError::Input),
    }
}

/// Switches off that the terminal shows what somebody types.
fn ask_secretly(question: &str) -> Result<String, RestoreError> {
    if !std::io::stdin().is_terminal() {
        return ask(question);
    }
    let set_echo = |mode: &str| {
        let status = Command::new("stty")
            .arg(mode)
            .stdin(Stdio::inherit())
            .status();
        status.is_ok_and(|status| status.success())
    };
    if !set_echo("-echo") {
        return Err(RestoreError::Input);
    }
    let answer = ask(question);
    set_echo("echo");
    println!();
    answer
}
