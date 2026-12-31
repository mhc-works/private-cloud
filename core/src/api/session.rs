use axum::Json;
use axum::extract::rejection::PathRejection;
use axum::extract::{FromRequestParts, Path, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use serde::Serialize;
use sqlx::types::Uuid;
use utoipa::ToSchema;

use super::{AppState, ErrorCode, ErrorResponse};
use crate::session::{self, DeviceSession, VerifiedSession};
use crate::user::{self, User};

#[derive(Serialize, ToSchema)]
pub struct SessionToken {
    /// Token of the new Session. The Core shows it only here.
    pub token: String,
}

/// The published Android App does not send the choice.
pub fn default_is_persistent() -> bool {
    true
}

/// Handlers take the Session that `check_access` verified. A public operation has none.
impl<S: Sync> FromRequestParts<S> for VerifiedSession {
    type Rejection = ErrorCode;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, ErrorCode> {
        parts
            .extensions
            .get()
            .copied()
            .ok_or(ErrorCode::NotSignedIn)
    }
}

/// The User of this Session
#[utoipa::path(
    get,
    path = "/me",
    responses(
        (status = 200, description = "The signed-in User", body = User),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database", body = ErrorResponse),
    )
)]
pub async fn get_me(
    State(state): State<AppState>,
    session: VerifiedSession,
) -> Result<Json<User>, ErrorCode> {
    user::of_session(&state.database, session)
        .await?
        .map(Json)
        .ok_or(ErrorCode::NotSignedIn)
}

/// The devices on which the User is signed in
///
/// Last used first, without expired Sessions.
#[utoipa::path(
    get,
    path = "/sessions",
    responses(
        (status = 200, description = "Sessions of the User", body = Vec<DeviceSession>),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database", body = ErrorResponse),
    )
)]
pub async fn list_sessions(
    State(state): State<AppState>,
    session: VerifiedSession,
) -> Result<Json<Vec<DeviceSession>>, ErrorCode> {
    Ok(Json(session::list(&state.database, session).await?))
}

/// Sign out a device
#[utoipa::path(
    delete,
    path = "/sessions/{id}",
    params(("id" = String, Path, description = "ID of the Session from `list_sessions`")),
    responses(
        (status = 204, description = "The Session is ended"),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 404, description = "`unknown_session`: it does not exist or belongs to another User", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database", body = ErrorResponse),
    )
)]
pub async fn end_session(
    State(state): State<AppState>,
    session: VerifiedSession,
    id: Result<Path<String>, PathRejection>,
) -> Result<StatusCode, ErrorCode> {
    let id = id
        .ok()
        .and_then(|Path(id)| Uuid::parse_str(&id).ok())
        .ok_or(ErrorCode::UnknownSession)?;
    if !session::end(&state.database, session, id).await? {
        return Err(ErrorCode::UnknownSession);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Sign out this device
#[utoipa::path(
    post,
    path = "/sign-out",
    responses(
        (status = 204, description = "The Session is ended"),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database", body = ErrorResponse),
    )
)]
pub async fn sign_out(
    State(state): State<AppState>,
    session: VerifiedSession,
) -> Result<StatusCode, ErrorCode> {
    // If another device ended the Session at the same moment, the goal is reached as well.
    session::end(&state.database, session, session.id()).await?;
    Ok(StatusCode::NO_CONTENT)
}
