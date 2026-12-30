use axum::Json;
use axum::extract::FromRequest;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use utoipa::ToSchema;

use crate::database::DatabaseError;

/// Why the Core rejected a request. The code is the only thing a client learns.
///
/// 401 and 403 mean a failed attempt: fail2ban counts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidInput,
    UnknownCeremony,
    PasskeyRejected,
    NotSignedIn,
    SignInRejected,
    InvalidCode,
    /// The operation is only for the Admin.
    AdminOnly,
    /// The passkey does not confirm the change.
    ConfirmationRejected,
    UnknownSession,
    /// The Core has no operation with this path and method.
    UnknownOperation,
    SetupCompleted,
    /// The Backup lacks something for this change; the operation says what.
    BackupNotReady,
    Internal,
    Unavailable,
}

#[derive(Serialize, ToSchema)]
pub struct ErrorResponse {
    error: ErrorCode,
}

impl ErrorCode {
    fn status(self) -> StatusCode {
        match self {
            Self::InvalidInput | Self::UnknownCeremony | Self::PasskeyRejected => {
                StatusCode::BAD_REQUEST
            }
            Self::NotSignedIn | Self::SignInRejected => StatusCode::UNAUTHORIZED,
            Self::InvalidCode | Self::AdminOnly | Self::ConfirmationRejected => {
                StatusCode::FORBIDDEN
            }
            Self::UnknownSession | Self::UnknownOperation => StatusCode::NOT_FOUND,
            Self::SetupCompleted | Self::BackupNotReady => StatusCode::CONFLICT,
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR,
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        }
    }
}

impl IntoResponse for ErrorCode {
    fn into_response(self) -> Response {
        (self.status(), Json(ErrorResponse { error: self })).into_response()
    }
}

/// Lets handlers use `?` on database calls; the kind goes to the log.
impl From<DatabaseError> for ErrorCode {
    fn from(error: DatabaseError) -> Self {
        tracing::error!(error_kind = error.kind(), "{error}");
        Self::Unavailable
    }
}

impl From<sqlx::Error> for ErrorCode {
    fn from(error: sqlx::Error) -> Self {
        DatabaseError::from(error).into()
    }
}

impl From<JsonRejection> for ErrorCode {
    fn from(_rejection: JsonRejection) -> Self {
        Self::InvalidInput
    }
}

/// JSON body of a request. Unlike `axum::Json`, it answers a broken body with a code instead of an error text.
#[derive(FromRequest)]
#[from_request(via(Json), rejection(ErrorCode))]
pub struct JsonBody<T>(pub T);
