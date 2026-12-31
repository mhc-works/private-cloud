//! Sessions: the sign-in of a User on one device.

use serde::{Deserialize, Serialize};
use sqlx::types::Uuid;
use sqlx::{Postgres, Transaction};
use utoipa::ToSchema;

use crate::database::{Database, DatabaseError, UserId};
use crate::secret;

/// Same limit as the column `core.sessions.device_name`.
const MAXIMUM_DEVICE_NAME_LENGTH: usize = 64;
/// RFC 3339 in UTC, as `to_char` of Postgres writes it.
pub const TIMESTAMP_FORMAT: &str = r#"YYYY-MM-DD"T"HH24:MI:SS"Z""#;

/// Name that a device gives itself, without control characters and outer spaces; `None` if nothing is left.
#[derive(Default, Deserialize)]
#[serde(try_from = "Option<String>")]
pub struct DeviceName(Option<String>);

#[derive(Debug, thiserror::Error)]
#[error("the device name is too long")]
pub struct DeviceNameTooLong;

impl TryFrom<Option<String>> for DeviceName {
    type Error = DeviceNameTooLong;

    fn try_from(typed: Option<String>) -> Result<Self, DeviceNameTooLong> {
        let printable: String = typed
            .unwrap_or_default()
            .chars()
            .filter(|character| !character.is_control())
            .collect();
        let name = printable.trim();
        if name.chars().count() > MAXIMUM_DEVICE_NAME_LENGTH {
            return Err(DeviceNameTooLong);
        }
        Ok(Self((!name.is_empty()).then(|| name.to_owned())))
    }
}

/// What a client says about the Session that it wants.
pub struct NewSession {
    pub device_name: DeviceName,
    pub is_persistent: bool,
}

/// Creates a Session and returns its token. The database keeps only the hash, so the token cannot be read again.
/// The transaction must belong to the User.
pub async fn create(
    transaction: &mut Transaction<'static, Postgres>,
    user_id: UserId,
    new_session: &NewSession,
) -> Result<String, DatabaseError> {
    let token = secret::random_token();
    sqlx::query(
        "INSERT INTO core.sessions (user_id, token_hash, device_name, is_persistent) VALUES ($1, $2, $3, $4)",
    )
    .bind(user_id.0)
    .bind(secret::hash(&token))
    .bind(&new_session.device_name.0)
    .bind(new_session.is_persistent)
    .execute(&mut **transaction)
    .await?;
    Ok(token)
}

/// Deletes the expired Sessions of all Users.
pub async fn delete_expired(database: &Database) -> Result<(), DatabaseError> {
    let mut transaction = database.begin_without_user().await?;
    sqlx::query("SELECT core.delete_expired_sessions()")
        .execute(&mut *transaction)
        .await?;
    Ok(transaction.commit().await?)
}

/// Proof that a request carries the token of a valid Session. Only `verify` creates it.
#[derive(Clone, Copy)]
pub struct VerifiedSession {
    id: Uuid,
    user_id: UserId,
}

impl VerifiedSession {
    pub fn id(self) -> Uuid {
        self.id
    }

    pub fn user_id(self) -> UserId {
        self.user_id
    }
}

/// Finds the Session of the token and records its use. `None` if the token is unknown or the Session expired.
pub async fn verify(
    database: &Database,
    token: &str,
) -> Result<Option<VerifiedSession>, DatabaseError> {
    let mut transaction = database.begin_without_user().await?;
    let session: Option<(Uuid, Uuid)> =
        sqlx::query_as("SELECT session_id, user_id FROM core.use_session($1)")
            .bind(secret::hash(token))
            .fetch_optional(&mut *transaction)
            .await?;
    transaction.commit().await?;
    Ok(session.map(|(id, user_id)| VerifiedSession {
        id,
        user_id: UserId(user_id),
    }))
}

/// An entry of the device list.
#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct DeviceSession {
    id: String,
    /// `null` if the device gave no name.
    #[schema(required)]
    device_name: Option<String>,
    #[schema(format = DateTime)]
    created_at: String,
    /// Up to one minute behind.
    #[schema(format = DateTime)]
    last_used_at: String,
    /// The Session of this request.
    is_current: bool,
}

/// The valid Sessions of the User, last used first. Row-Level-Security leaves out foreign and expired ones.
pub async fn list(
    database: &Database,
    session: VerifiedSession,
) -> Result<Vec<DeviceSession>, DatabaseError> {
    let mut transaction = database.begin_for_user(session.user_id).await?;
    Ok(sqlx::query_as(
        "SELECT id::text, device_name,
                to_char(created_at AT TIME ZONE 'UTC', $1) AS created_at,
                to_char(last_used_at AT TIME ZONE 'UTC', $1) AS last_used_at,
                id = $2 AS is_current
           FROM core.sessions
          ORDER BY sessions.last_used_at DESC, sessions.created_at DESC",
    )
    .bind(TIMESTAMP_FORMAT)
    .bind(session.id)
    .fetch_all(&mut *transaction)
    .await?)
}

/// Ends a Session of the User. `false` if there is none with this ID; Row-Level-Security hides foreign ones.
pub async fn end(
    database: &Database,
    session: VerifiedSession,
    ended_id: Uuid,
) -> Result<bool, DatabaseError> {
    let mut transaction = database.begin_for_user(session.user_id).await?;
    let ended = sqlx::query("DELETE FROM core.sessions WHERE id = $1")
        .bind(ended_id)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(ended.rows_affected() > 0)
}
