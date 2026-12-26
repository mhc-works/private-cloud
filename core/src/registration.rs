//! What Setup and recovery share: a User registers a passkey and is signed in.

use sqlx::types::Json;
use sqlx::{Postgres, Transaction};
use webauthn_rs_core::proto::Credential;

use crate::database::{DatabaseError, UserId};
use crate::secret::SecretHash;
use crate::session::{self, DeviceName};

/// The User for whom a begun registration is.
pub struct RegisteringUser {
    pub id: UserId,
    pub name: String,
    /// The Setup Code or Recovery Code of the beginning. It must still be valid at the end.
    pub code_hash: SecretHash,
}

/// Last step: stores the passkey, creates a Session, commits and returns the token of the Session.
/// The transaction must belong to the User.
pub async fn finish(
    mut transaction: Transaction<'static, Postgres>,
    user_id: UserId,
    credential: &Credential,
    device_name: &DeviceName,
) -> Result<String, DatabaseError> {
    sqlx::query(
        "INSERT INTO core.passkeys (credential_id, user_id, credential) VALUES ($1, $2, $3)",
    )
    .bind(&credential.cred_id)
    .bind(user_id.0)
    .bind(Json(credential))
    .execute(&mut *transaction)
    .await?;
    let token = session::create(&mut transaction, user_id, device_name).await?;
    transaction.commit().await?;
    Ok(token)
}
