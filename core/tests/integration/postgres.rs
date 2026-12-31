//! Real Postgres for tests: one container per test binary, a fresh database per test.
//! The roles match production: the migration role owns the tables, the Core uses a login role without rights.

use std::net::Ipv4Addr;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use private_cloud_core::database::{Database, migrate};
use sqlx::postgres::{PgConnectOptions, PgConnection};
use sqlx::{AssertSqlSafe, ConnectOptions, Connection, Decode, Executor, Postgres, Type};
use tokio::sync::OnceCell;

const IMAGE: &str = "postgres:17-alpine";
const UNSUPPORTED_IMAGE: &str = "postgres:15-alpine";
const POSTGRES_PORT: &str = "5432";
/// Includes the download of the image.
const START_TIMEOUT: Duration = Duration::from_secs(180);
const RETRY_INTERVAL: Duration = Duration::from_millis(50);

const ADMIN_ROLE: &str = "postgres";
/// Login role of the Core.
pub const LOGIN_ROLE: &str = "core_login";
/// Login role that lacks the right to switch to the restricted role.
const LOGIN_ROLE_WITHOUT_SWITCH: &str = "core_login_without_switch";
/// Login role of the service of the Backup; a migration creates it.
const BACKUP_ROLE: &str = "core_backup";
const PASSWORD: &str = "only-for-tests";
const MIGRATED_TEMPLATE: &str = "migrated_template";

static SERVER: OnceCell<Server> = OnceCell::const_new();
static NEXT_DATABASE: AtomicU32 = AtomicU32::new(1);

struct Server {
    /// Holds the standard input of the container open; see `start`.
    _container: Child,
    port: u16,
}

impl Server {
    /// The container lives as long as its standard input. It closes when the test process ends, for whatever reason,
    /// so no container is left behind.
    async fn start(image: &str) -> Self {
        let name = format!(
            "private-cloud-core-test-{}-{}",
            std::process::id(),
            next_number()
        );
        let container = Command::new("docker")
            .args(["run", "--rm", "--interactive", "--name", &name])
            .args(["--publish", &format!("127.0.0.1::{POSTGRES_PORT}")])
            .args(["--env", &format!("POSTGRES_PASSWORD={PASSWORD}"), image])
            .args([
                "sh",
                "-c",
                "docker-entrypoint.sh postgres -c fsync=off & cat",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("docker is needed for the tests");
        let port = retry("the container publishes its port", || published_port(&name)).await;
        let server = Self {
            _container: container,
            port,
        };
        retry("Postgres accepts connections", async || {
            server.admin_options(ADMIN_ROLE).connect().await.ok()
        })
        .await;
        server
    }

    fn admin_options(&self, database: &str) -> PgConnectOptions {
        format!(
            "postgres://{ADMIN_ROLE}:{PASSWORD}@{}:{}/{database}",
            Ipv4Addr::LOCALHOST,
            self.port
        )
        .parse()
        .unwrap()
    }
}

pub async fn retry<T>(condition: &str, mut attempt: impl AsyncFnMut() -> Option<T>) -> T {
    let attempts = async {
        loop {
            if let Some(result) = attempt().await {
                return result;
            }
            tokio::time::sleep(RETRY_INTERVAL).await;
        }
    };
    tokio::time::timeout(START_TIMEOUT, attempts)
        .await
        .unwrap_or_else(|_| panic!("timed out: {condition}"))
}

async fn published_port(container: &str) -> Option<u16> {
    let output = Command::new("docker")
        .args(["port", container, POSTGRES_PORT])
        .output()
        .unwrap();
    let address = String::from_utf8(output.stdout).unwrap();
    address.trim().rsplit(':').next()?.parse().ok()
}

pub fn next_number() -> u32 {
    NEXT_DATABASE.fetch_add(1, Ordering::Relaxed)
}

/// Server with the roles of production and a migrated database to copy.
async fn server() -> &'static Server {
    SERVER
        .get_or_init(|| async {
            let server = Server::start(IMAGE).await;
            let mut admin = server.admin_options(ADMIN_ROLE).connect().await.unwrap();
            execute(&mut admin, &format!("CREATE DATABASE {MIGRATED_TEMPLATE}")).await;
            migrate(&server.admin_options(MIGRATED_TEMPLATE))
                .await
                .unwrap();
            execute(
                &mut admin,
                &format!(
                    "CREATE ROLE {LOGIN_ROLE} LOGIN PASSWORD '{PASSWORD}';
                     CREATE ROLE {LOGIN_ROLE_WITHOUT_SWITCH} LOGIN PASSWORD '{PASSWORD}';
                     ALTER ROLE {BACKUP_ROLE} LOGIN PASSWORD '{PASSWORD}';
                     GRANT core_user TO {LOGIN_ROLE} WITH INHERIT FALSE, SET TRUE;
                     GRANT core_user TO {LOGIN_ROLE_WITHOUT_SWITCH} WITH INHERIT TRUE, SET FALSE;"
                ),
            )
            .await;
            admin.close().await.unwrap();
            server
        })
        .await
}

async fn execute(connection: &mut PgConnection, sql: &str) {
    connection.execute(AssertSqlSafe(sql)).await.unwrap();
}

/// A fresh database on the shared server.
pub struct TestDatabase {
    name: String,
    port: u16,
}

impl TestDatabase {
    pub async fn migrated() -> Self {
        Self::create(&format!("TEMPLATE {MIGRATED_TEMPLATE}")).await
    }

    pub async fn empty() -> Self {
        Self::create("").await
    }

    async fn create(options: &str) -> Self {
        let server = server().await;
        let name = format!("test_{}", next_number());
        let mut admin = server.admin_options(ADMIN_ROLE).connect().await.unwrap();
        execute(&mut admin, &format!("CREATE DATABASE {name} {options}")).await;
        Self {
            name,
            port: server.port,
        }
    }

    /// Deletes the database with all data and sets up an empty Core in its place.
    pub async fn replace_with_empty_core(&self) {
        let options: PgConnectOptions = self.admin_url().parse().unwrap();
        let mut admin = options.database(ADMIN_ROLE).connect().await.unwrap();
        let name = &self.name;
        execute(&mut admin, &format!("DROP DATABASE {name} WITH (FORCE)")).await;
        execute(
            &mut admin,
            &format!("CREATE DATABASE {name} TEMPLATE {MIGRATED_TEMPLATE}"),
        )
        .await;
    }

    /// New connections fail from now on.
    pub async fn close(&self) {
        let options: PgConnectOptions = self.admin_url().parse().unwrap();
        let mut admin = options.database(ADMIN_ROLE).connect().await.unwrap();
        execute(
            &mut admin,
            &format!("ALTER DATABASE {} ALLOW_CONNECTIONS false", self.name),
        )
        .await;
    }

    /// The database of this test and those that a restore makes beside it. Other tests use the same server.
    pub async fn database_names(&self) -> Vec<String> {
        self.fetch_as_admin(
            "SELECT array_agg(datname::text) FROM pg_database
              WHERE datname = current_database() OR starts_with(datname, current_database() || '_')",
        )
        .await
    }

    fn url(&self, role: &str, password: &str) -> String {
        format!(
            "postgres://{role}:{password}@{}:{}/{}",
            Ipv4Addr::LOCALHOST,
            self.port,
            self.name
        )
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn admin_url(&self) -> String {
        self.url(ADMIN_ROLE, PASSWORD)
    }

    pub fn login_url(&self) -> String {
        self.url(LOGIN_ROLE, PASSWORD)
    }

    pub fn backup_url(&self) -> String {
        self.url(BACKUP_ROLE, PASSWORD)
    }

    pub fn login_url_without_switch(&self) -> String {
        self.url(LOGIN_ROLE_WITHOUT_SWITCH, PASSWORD)
    }

    pub fn login_url_with_password(&self, password: &str) -> String {
        self.url(LOGIN_ROLE, password)
    }

    /// Access as the Core has it.
    pub fn database(&self) -> Database {
        Database::new(self.login_url().parse().unwrap())
    }

    /// Reads a single value past the Core.
    pub async fn fetch_as_admin<T>(&self, sql: &str) -> T
    where
        T: for<'row> Decode<'row, Postgres> + Type<Postgres> + Send + Unpin,
    {
        let options: PgConnectOptions = self.admin_url().parse().unwrap();
        sqlx::query_scalar(AssertSqlSafe(sql))
            .fetch_one(&mut options.connect().await.unwrap())
            .await
            .unwrap()
    }

    /// Prepares data past the Core, as the owner of the tables.
    pub async fn execute_as_admin(&self, sql: &str) {
        let options: PgConnectOptions = self.admin_url().parse().unwrap();
        execute(&mut options.connect().await.unwrap(), sql).await;
    }

    pub async fn complete_setup_as_admin(&self) {
        self.execute_as_admin(
            "INSERT INTO core.users (id, name, role)
               VALUES ('00000000-0000-0000-0000-00000000000a', 'Ada', 'admin');
             INSERT INTO core.setup (first_user_id) VALUES ('00000000-0000-0000-0000-00000000000a');",
        )
        .await;
    }
}

/// Server that is older than the Core supports. The container stops when the value is dropped.
pub struct UnsupportedServer(Server);

impl UnsupportedServer {
    pub async fn start() -> Self {
        Self(Server::start(UNSUPPORTED_IMAGE).await)
    }

    pub fn admin_url(&self) -> String {
        format!(
            "postgres://{ADMIN_ROLE}:{PASSWORD}@{}:{}/{ADMIN_ROLE}",
            Ipv4Addr::LOCALHOST,
            self.0.port
        )
    }
}
