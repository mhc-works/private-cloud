//! The trial restore: the service loads the newest Backup of a target into a throw-away server of its own. The real
//! database is not involved.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use sqlx::Connection;
use tokio::process::{Child, Command};

use super::BackupError;
use super::dump::{self, PostgresServer};
use super::program;
use super::repository::{NEWEST, Repository};

pub const DIRECTORY: &str = "/var/lib/private-cloud-backup/trial";
const ADMIN_ROLE: &str = "postgres";
/// The roles that the dump gives rights to.
const ROLES: &str = "CREATE ROLE core_user; CREATE ROLE core_backup";
const START_TIMEOUT: Duration = Duration::from_secs(60);
const RETRY_INTERVAL: Duration = Duration::from_millis(200);

/// Restores everything and compares it with what was backed up.
pub async fn run(repository: &Repository) -> Result<(), BackupError> {
    let directory = Path::new(DIRECTORY);
    let result = async {
        dump::create_empty_directory(directory).ok()?;
        repository.check_structure().await.ok()?;
        let files = repository.restore(NEWEST, directory).await.ok()?;
        let server = TemporaryServer::start(directory).await?;
        let mut admin = server.address.connect().await.ok()?;
        sqlx::raw_sql(ROLES).execute(&mut admin).await.ok()?;
        dump::load(&files, &server.address).await.ok()?;
        let _ = admin.close().await;
        Some(())
    }
    .await;
    let _ = dump::remove_directory(directory);
    result.ok_or(BackupError::NotRestorable)
}

/// Reachable only through a socket in its directory. It ends with this value.
struct TemporaryServer {
    _process: Child,
    address: PostgresServer,
}

impl TemporaryServer {
    async fn start(directory: &Path) -> Option<Self> {
        let data: PathBuf = directory.join("postgres");
        let mut create = program::command("initdb");
        create
            .args([
                "--username",
                ADMIN_ROLE,
                "--auth=trust",
                "--encoding=UTF8",
                "--no-locale",
                "--no-sync",
                "--pgdata",
            ])
            .arg(&data);
        if !program::run(&mut create, "", START_TIMEOUT)
            .await
            .is_success()
        {
            return None;
        }
        let mut start: Command = program::command("postgres");
        start
            .arg("-D")
            .arg(&data)
            .arg("-k")
            .arg(directory)
            .args([
                "-c",
                "listen_addresses=",
                "-c",
                "fsync=off",
                "-c",
                "shared_buffers=16MB",
                "-c",
                "max_connections=10",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        let server = Self {
            _process: start.spawn().ok()?,
            address: PostgresServer {
                host: directory.to_string_lossy().into_owned(),
                port: PostgresServer::DEFAULT_PORT,
                user: ADMIN_ROLE.to_owned(),
                password: String::new(),
                database: ADMIN_ROLE.to_owned(),
            },
        };
        let ready = async {
            while server.address.connect().await.is_err() {
                tokio::time::sleep(RETRY_INTERVAL).await;
            }
        };
        tokio::time::timeout(START_TIMEOUT, ready).await.ok()?;
        Some(server)
    }
}
