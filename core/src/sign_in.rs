//! The sign-in with an existing passkey. The passkey names its User, so nobody types a name.

use sqlx::types::{Json, Uuid};
use sqlx::{Postgres, Transaction};
use webauthn_rs_core::proto::{AuthenticationState, Credential, PublicKeyCredential};

use crate::database::{Database, DatabaseError, UserId};
use crate::passkey::Passkeys;
use crate::session::{self, DeviceName, VerifiedSession};

#[derive(Debug, thiserror::Error)]
pub enum SignInError {
    /// Deliberately without a reason.
    #[error("the sign-in is rejected")]
    Rejected,
    #[error(transparent)]
    Database(#[from] DatabaseError),
}

impl From<sqlx::Error> for SignInError {
    fn from(error: sqlx::Error) -> Self {
        Self::Database(error.into())
    }
}

/// Checks the `AuthenticationResponseJSON` of the device, creates a Session and returns its token.
pub async fn complete(
    database: &Database,
    passkeys: &Passkeys,
    authentication: &AuthenticationState,
    answer: &str,
    device_name: &DeviceName,
) -> Result<String, SignInError> {
    // The passkey stays locked until the Session exists. A recovery that deletes the passkeys first and the Sessions
    // afterwards therefore leaves no Session behind.
    let (mut transaction, user_id) =
        check_passkey(database, passkeys, authentication, answer).await?;
    let token = session::create(&mut transaction, user_id, device_name).await?;
    transaction.commit().await?;
    Ok(token)
}

/// Checks that the User of the Session is present and has a passkey, for a change that a stolen Session must not allow.
pub async fn confirm(
    database: &Database,
    passkeys: &Passkeys,
    authentication: &AuthenticationState,
    answer: &str,
    session: VerifiedSession,
) -> Result<(), SignInError> {
    let (transaction, user_id) = check_passkey(database, passkeys, authentication, answer).await?;
    if user_id != session.user_id() {
        return Err(SignInError::Rejected);
    }
    Ok(transaction.commit().await?)
}

/// Returns the User of the passkey and a transaction that belongs to this User and holds the new counter.
async fn check_passkey(
    database: &Database,
    passkeys: &Passkeys,
    authentication: &AuthenticationState,
    answer: &str,
) -> Result<(Transaction<'static, Postgres>, UserId), SignInError> {
    let answer: PublicKeyCredential =
        serde_json::from_str(answer).map_err(|_| SignInError::Rejected)?;
    let user_id = answer
        .get_user_unique_id()
        .and_then(|id| Uuid::from_slice(id).ok())
        .map(UserId)
        .ok_or(SignInError::Rejected)?;

    // The User is only claimed until the signature is checked. Row-Level-Security shows only passkeys of this User.
    let mut transaction = database.begin_for_user(user_id).await?;
    // Because of the lock two answers cannot use the same counter.
    let Json(mut credential): Json<Credential> = sqlx::query_scalar(
        "SELECT credential FROM core.passkeys WHERE credential_id = $1 FOR UPDATE",
    )
    .bind(answer.get_credential_id())
    .fetch_optional(&mut *transaction)
    .await?
    .ok_or(SignInError::Rejected)?;
    let result = passkeys
        .complete_authentication(&answer, authentication, &credential)
        .map_err(|_| SignInError::Rejected)?;
    if result.needs_update() {
        credential.counter = result.counter();
        credential.backup_state = result.backup_state();
        sqlx::query("UPDATE core.passkeys SET credential = $1 WHERE credential_id = $2")
            .bind(Json(&credential))
            .bind(&credential.cred_id)
            .execute(&mut *transaction)
            .await?;
    }
    Ok((transaction, user_id))
}
