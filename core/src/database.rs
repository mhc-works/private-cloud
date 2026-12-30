//! Access to Postgres. The pool is private: every query runs in a transaction that has switched to the restricted
//! role, so Row-Level-Security always applies.

use std::time::Duration;

use sqlx::migrate::Migrator;
use sqlx::postgres::{PgConnectOptions, PgConnection, PgPoolOptions};
use sqlx::types::Uuid;
use sqlx::{ConnectOptions, PgPool, Postgres, Transaction};

static MIGRATOR: Migrator = sqlx::migrate!();

const RESTRICTED_ROLE: &str = "core_user";
/// 16.0 in the format of `server_version_num`.
const MINIMUM_POSTGRES_VERSION: i32 = 160_000;
/// SQLSTATE class "invalid authorization specification".
const AUTHENTICATION_ERROR_CLASS: &str = "28";
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(2);
const OWNER_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// Carries no driver error, because its text can contain the connection URL or content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DatabaseError {
    #[error("the database is not reachable")]
    Connection,
    #[error("the database rejected the credentials")]
    Authentication,
    #[error("the database rejected a query")]
    Query,
    #[error("the migration failed")]
    Migration,
    #[error("PostgreSQL 16 or newer is required")]
    PostgresTooOld,
    #[error("the login role of the Core must not be a superuser")]
    SuperuserRole,
    #[error("the login role of the Core cannot switch to the restricted role")]
    RoleCannotSwitch,
}

impl DatabaseError {
    /// The Core must not run with this server or login role.
    pub fn is_refusal(self) -> bool {
        matches!(
            self,
            Self::PostgresTooOld | Self::SuperuserRole | Self::RoleCannotSwitch
        )
    }

    /// Fixed identifier for the log.
    pub fn kind(self) -> &'static str {
        match self {
            Self::Connection => "connection",
            Self::Authentication => "authentication",
            Self::Query => "query",
            Self::Migration => "migration",
            Self::PostgresTooOld => "postgres_too_old",
            Self::SuperuserRole => "superuser_role",
            Self::RoleCannotSwitch => "role_cannot_switch",
        }
    }
}

impl From<sqlx::Error> for DatabaseError {
    fn from(error: sqlx::Error) -> Self {
        match error {
            sqlx::Error::Database(error)
                if error
                    .code()
                    .is_some_and(|code| code.starts_with(AUTHENTICATION_ERROR_CLASS)) =>
            {
                Self::Authentication
            }
            sqlx::Error::Io(_)
            | sqlx::Error::Tls(_)
            | sqlx::Error::PoolTimedOut
            | sqlx::Error::PoolClosed => Self::Connection,
            _ => Self::Query,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UserId(pub Uuid);

#[derive(Clone)]
pub struct Database {
    pool: PgPool,
}

impl Database {
    /// Does not connect yet: the Core also starts, and reports its status, without Postgres.
    pub fn new(options: PgConnectOptions) -> Self {
        let pool = PgPoolOptions::new()
            .acquire_timeout(ACQUIRE_TIMEOUT)
            .connect_lazy_with(options);
        Self { pool }
    }

    /// Transaction that sees only the rows of this User. Dropping it without `commit` rolls back.
    pub async fn begin_for_user(
        &self,
        user_id: UserId,
    ) -> Result<Transaction<'static, Postgres>, DatabaseError> {
        self.begin(&user_id.0.to_string()).await
    }

    /// Transaction that sees no row of any User, for operations before the User is known.
    pub async fn begin_without_user(
        &self,
    ) -> Result<Transaction<'static, Postgres>, DatabaseError> {
        self.begin("").await
    }

    /// Role and User end with the transaction, so they never stay on the pooled connection.
    async fn begin(&self, user_id: &str) -> Result<Transaction<'static, Postgres>, DatabaseError> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query("SELECT set_config('role', $1, true), set_config('core.user_id', $2, true)")
            .bind(RESTRICTED_ROLE)
            .bind(user_id)
            .execute(&mut *transaction)
            .await?;
        Ok(transaction)
    }

    /// Checks that this server and login role are fit to enforce Row-Level-Security. The only queries without a switch to
    /// the restricted role: they examine the login role itself and read no data.
    pub async fn check_login_role(&self) -> Result<(), DatabaseError> {
        let (version, is_superuser): (i32, bool) = sqlx::query_as(
            "SELECT current_setting('server_version_num')::int, rolsuper FROM pg_roles WHERE rolname = current_user",
        )
        .fetch_one(&self.pool)
        .await?;
        if version < MINIMUM_POSTGRES_VERSION {
            return Err(DatabaseError::PostgresTooOld);
        }
        if is_superuser {
            return Err(DatabaseError::SuperuserRole);
        }
        // A separate query, because the privilege 'SET' is an error before PostgreSQL 16.
        let can_switch: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM pg_roles WHERE rolname = $1 AND pg_has_role(current_user, oid, 'SET'))",
        )
        .bind(RESTRICTED_ROLE)
        .fetch_one(&self.pool)
        .await?;
        if !can_switch {
            return Err(DatabaseError::RoleCannotSwitch);
        }
        Ok(())
    }
}

/// Connection with the role that owns the tables. Row-Level-Security does not apply to it, so only the commands of the
/// Admin use it, never the API.
pub async fn connect_as_owner(options: &PgConnectOptions) -> Result<PgConnection, DatabaseError> {
    Ok(
        tokio::time::timeout(OWNER_CONNECT_TIMEOUT, options.connect())
            .await
            .map_err(|_elapsed| DatabaseError::Connection)??,
    )
}

/// Leaves a trace of an issued code in the log of Postgres. The command runs in a container that Docker deletes with its
/// log; the log of the database server stays.
pub async fn log_issued_code(owner: &mut PgConnection) -> Result<(), DatabaseError> {
    sqlx::query("DO $$ BEGIN RAISE LOG 'the Admin issued a Setup Code or a Recovery Code'; END $$")
        .execute(owner)
        .await?;
    Ok(())
}

/// The version of the schema that this Core has after `migrate`.
pub fn newest_migration() -> i64 {
    MIGRATOR
        .iter()
        .map(|migration| migration.version)
        .max()
        .unwrap_or_default()
}

/// Applies the open migrations with the role that owns the tables.
pub async fn migrate(options: &PgConnectOptions) -> Result<(), DatabaseError> {
    let mut connection = connect_as_owner(options).await?;
    MIGRATOR
        .run(&mut connection)
        .await
        .map_err(|_| DatabaseError::Migration)
}
