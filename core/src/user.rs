//! Users.

use serde::Serialize;
use utoipa::ToSchema;

use crate::database::{Database, DatabaseError};
use crate::session::VerifiedSession;

#[derive(Serialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
enum UserRole {
    Admin,
    User,
}

#[derive(Serialize, ToSchema, sqlx::FromRow)]
pub struct User {
    id: String,
    name: String,
    role: UserRole,
}

/// `None` if the User was deleted after the check of the Session.
pub async fn of_session(
    database: &Database,
    session: VerifiedSession,
) -> Result<Option<User>, DatabaseError> {
    let mut transaction = database.begin_for_user(session.user_id()).await?;
    Ok(
        sqlx::query_as("SELECT id::text, name, role FROM core.users")
            .fetch_optional(&mut *transaction)
            .await?,
    )
}
