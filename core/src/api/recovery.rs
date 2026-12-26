use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use utoipa::ToSchema;

use super::registration::{self, CompleteRegistrationRequest, PasskeyRegistration};
use super::session::SessionToken;
use super::{AppState, ErrorCode, ErrorResponse, JsonBody};
use crate::one_time_code::OneTimeCode;
use crate::recovery::{self, RecoveryError};

#[derive(Deserialize, ToSchema)]
pub struct BeginRecoveryRequest {
    /// The Recovery Code from the Pi. Separators and case do not matter.
    code: String,
}

/// Every rejected code goes to the log.
impl From<RecoveryError> for ErrorCode {
    fn from(error: RecoveryError) -> Self {
        match error {
            RecoveryError::InvalidCode => {
                tracing::warn!("a Recovery Code was rejected");
                Self::InvalidCode
            }
            RecoveryError::Database(error) => error.into(),
        }
    }
}

/// Begin the recovery of a User who lost the passkey
///
/// Checks the Recovery Code and returns the options for a new passkey of the same User. Nothing changes yet.
#[utoipa::path(
    post,
    path = "/recovery/begin",
    security(()),
    request_body = BeginRecoveryRequest,
    responses(
        (status = 200, description = "Options for the passkey", body = PasskeyRegistration),
        (status = 400, description = "`invalid_input`", body = ErrorResponse),
        (status = 403, description = "`invalid_code`", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database or no certificate of the Android App", body = ErrorResponse),
    )
)]
pub async fn begin_recovery(
    State(state): State<AppState>,
    JsonBody(request): JsonBody<BeginRecoveryRequest>,
) -> Result<Json<PasskeyRegistration>, ErrorCode> {
    let passkeys = state.passkeys()?;
    let code_hash = OneTimeCode::from_typed(&request.code).hash();
    let user = recovery::find_user(&state.database, code_hash).await?;
    registration::begin(passkeys, &state.recovery_ceremonies, user)
}

/// Complete the recovery
///
/// Uses up the Recovery Code, deletes all passkeys and Sessions of the User, and creates the new passkey and a Session
/// for this device.
#[utoipa::path(
    post,
    path = "/recovery/complete",
    security(()),
    request_body = CompleteRegistrationRequest,
    responses(
        (status = 200, description = "The passkey is replaced and the User is signed in", body = SessionToken),
        (status = 400, description = "`invalid_input`, `unknown_ceremony` or `passkey_rejected`", body = ErrorResponse),
        (status = 403, description = "`invalid_code`: the code expired, was used or was replaced in the meantime", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database or no certificate of the Android App", body = ErrorResponse),
    )
)]
pub async fn complete_recovery(
    State(state): State<AppState>,
    JsonBody(request): JsonBody<CompleteRegistrationRequest>,
) -> Result<Json<SessionToken>, ErrorCode> {
    let passkeys = state.passkeys()?;
    let (user, credential) =
        registration::complete(passkeys, &state.recovery_ceremonies, &request)?;
    let token =
        recovery::complete(&state.database, &user, &credential, &request.device_name).await?;
    Ok(Json(SessionToken { token }))
}
