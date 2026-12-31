//! The Setup: the first User of a fresh Core becomes Admin.

use sqlx::{PgConnection, Postgres, Transaction};
use webauthn_rs_core::proto::Credential;

use crate::database::{Database, DatabaseError};
use crate::one_time_code::{self, OneTimeCode};
use crate::registration::{self, RegisteringUser};
use crate::secret::SecretHash;
use crate::session::NewSession;

#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    #[error("the Setup is completed")]
    Completed,
    #[error("the Setup Code is not valid")]
    InvalidCode,
    #[error(transparent)]
    Database(#[from] DatabaseError),
}

impl From<sqlx::Error> for SetupError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error.into())
    }
}

pub async fn is_completed(
    transaction: &mut Transaction<'static, Postgres>,
) -> Result<bool, DatabaseError> {
    Ok(sqlx::query_scalar("SELECT EXISTS (SELECT FROM core.setup)")
        .fetch_one(&mut **transaction)
        .await?)
}

/// Transaction without a User, as long as the Setup is open.
async fn begin_while_open(
    database: &Database,
) -> Result<Transaction<'static, Postgres>, SetupError> {
    let mut transaction = database.begin_without_user().await?;
    if is_completed(&mut transaction).await? {
        return Err(SetupError::Completed);
    }
    Ok(transaction)
}

pub async fn ensure_open(database: &Database) -> Result<(), SetupError> {
    begin_while_open(database).await.map(drop)
}

/// Replaces the previous Setup Code. Needs the role that owns the tables; the role of the API may not create codes.
/// `None` after the Setup.
pub async fn issue_code(owner: &mut PgConnection) -> Result<Option<OneTimeCode>, DatabaseError> {
    let code = OneTimeCode::generate();
    let issued_code = sqlx::query(
        "INSERT INTO core.setup_code (code_hash, expires_at)
           SELECT $1, now() + $2 WHERE NOT EXISTS (SELECT FROM core.setup)
         ON CONFLICT (single_row) DO UPDATE SET code_hash = excluded.code_hash, expires_at = excluded.expires_at",
    )
    .bind(code.hash())
    .bind(one_time_code::VALIDITY)
    .execute(owner)
    .await?;
    Ok((issued_code.rows_affected() > 0).then_some(code))
}

pub async fn check_code(database: &Database, code_hash: SecretHash) -> Result<(), SetupError> {
    let mut transaction = begin_while_open(database).await?;
    let is_valid: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM core.setup_code WHERE code_hash = $1 AND expires_at > now())",
    )
    .bind(code_hash)
    .fetch_one(&mut *transaction)
    .await?;
    if !is_valid {
        return Err(SetupError::InvalidCode);
    }
    Ok(())
}

/// Creates the first User with passkey and Session, all or nothing, and returns the token of the Session.
pub async fn complete(
    database: &Database,
    user: &RegisteringUser,
    credential: &Credential,
    new_session: &NewSession,
) -> Result<String, SetupError> {
    let mut transaction = database.begin_for_user(user.id).await?;
    // The database decides who is first: a simultaneous completion waits here for this one and then inserts nothing.
    let setup =
        sqlx::query("INSERT INTO core.setup (first_user_id) VALUES ($1) ON CONFLICT DO NOTHING")
            .bind(user.id.0)
            .execute(&mut *transaction)
            .await?;
    if setup.rows_affected() == 0 {
        return Err(SetupError::Completed);
    }
    let used_code =
        sqlx::query("DELETE FROM core.setup_code WHERE code_hash = $1 AND expires_at > now()")
            .bind(user.code_hash)
            .execute(&mut *transaction)
            .await?;
    if used_code.rows_affected() == 0 {
        return Err(SetupError::InvalidCode);
    }
    sqlx::query("INSERT INTO core.users (id, name, role) VALUES ($1, $2, 'admin')")
        .bind(user.id.0)
        .bind(&user.name)
        .execute(&mut *transaction)
        .await?;
    Ok(registration::finish(transaction, user.id, credential, new_session).await?)
}
