//! The recovery: a User who lost the passkey registers a new one with a Recovery Code. All old access ends.

use sqlx::PgConnection;
use sqlx::types::Uuid;
use webauthn_rs_core::proto::Credential;

use crate::database::{Database, DatabaseError, UserId};
use crate::one_time_code::{self, OneTimeCode};
use crate::registration::{self, RegisteringUser};
use crate::secret::SecretHash;
use crate::session::DeviceName;

#[derive(Debug, thiserror::Error)]
pub enum RecoveryError {
    #[error("the Recovery Code is not valid")]
    InvalidCode,
    #[error(transparent)]
    Database(#[from] DatabaseError),
}

impl From<sqlx::Error> for RecoveryError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error.into())
    }
}

/// Replaces the previous Recovery Code of the User with exactly this name; `None` if there is no such User. Needs
/// the role that owns the tables; the role of the API may not create codes.
pub async fn issue_code(
    owner: &mut PgConnection,
    user_name: &str,
) -> Result<Option<OneTimeCode>, DatabaseError> {
    let code = OneTimeCode::generate();
    // User names are unique, so this is at most one row.
    let issued_code = sqlx::query(
        "INSERT INTO core.recovery_codes (user_id, code_hash, expires_at)
           SELECT id, $2, now() + $3 FROM core.users WHERE name = $1
         ON CONFLICT (user_id) DO UPDATE SET code_hash = excluded.code_hash, expires_at = excluded.expires_at",
    )
    .bind(user_name)
    .bind(code.hash())
    .bind(one_time_code::VALIDITY)
    .execute(owner)
    .await?;
    Ok((issued_code.rows_affected() > 0).then_some(code))
}

/// The User to whom the code belongs, as long as it is valid. This does not use it up.
pub async fn find_user(
    database: &Database,
    code_hash: SecretHash,
) -> Result<RegisteringUser, RecoveryError> {
    let mut transaction = database.begin_without_user().await?;
    let (id, name): (Uuid, String) =
        sqlx::query_as("SELECT user_id, user_name FROM core.find_recovery($1)")
            .bind(code_hash)
            .fetch_optional(&mut *transaction)
            .await?
            .ok_or(RecoveryError::InvalidCode)?;
    Ok(RegisteringUser {
        id: UserId(id),
        name,
        code_hash,
    })
}

/// Replaces all passkeys and Sessions of the User by the new ones, all or nothing, and returns the token of the Session.
pub async fn complete(
    database: &Database,
    user: &RegisteringUser,
    credential: &Credential,
    device_name: &DeviceName,
) -> Result<String, RecoveryError> {
    let mut transaction = database.begin_for_user(user.id).await?;
    // A simultaneous recovery with the same code waits here for this one and then finds no code.
    let used_code =
        sqlx::query("DELETE FROM core.recovery_codes WHERE code_hash = $1 AND expires_at > now()")
            .bind(user.code_hash)
            .execute(&mut *transaction)
            .await?;
    if used_code.rows_affected() == 0 {
        return Err(RecoveryError::InvalidCode);
    }
    // Passkeys first, in a statement of its own: it waits for a running sign-in, which locks its passkey until its
    // Session is committed. Only a statement that starts afterwards sees that Session.
    sqlx::query("DELETE FROM core.passkeys")
        .execute(&mut *transaction)
        .await?;
    sqlx::query("DELETE FROM core.sessions")
        .execute(&mut *transaction)
        .await?;
    let token = registration::finish(transaction, user.id, credential, device_name).await?;
    tracing::info!("a passkey was replaced with a Recovery Code");
    Ok(token)
}
