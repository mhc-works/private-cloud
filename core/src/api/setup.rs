use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use sqlx::types::uuid;
use utoipa::ToSchema;

use super::registration::{self, CompleteRegistrationRequest, PasskeyRegistration};
use super::session::SessionToken;
use super::{AppState, ErrorCode, ErrorResponse, JsonBody};
use crate::database::UserId;
use crate::one_time_code::OneTimeCode;
use crate::registration::RegisteringUser;
use crate::setup::{self, SetupError};

/// Same limit as the column `core.users.name`.
const MAXIMUM_NAME_LENGTH: usize = 64;

#[derive(Deserialize, ToSchema)]
pub struct BeginSetupRequest {
    /// Name of the first User, 1 to 64 characters without control characters. Outer spaces are removed.
    name: String,
    /// The Setup Code from the Pi. Separators and case do not matter.
    code: String,
}

impl From<SetupError> for ErrorCode {
    fn from(error: SetupError) -> Self {
        match error {
            SetupError::Completed => Self::SetupCompleted,
            SetupError::InvalidCode => Self::InvalidCode,
            SetupError::Database(error) => error.into(),
        }
    }
}

fn user_name(typed: &str) -> Result<String, ErrorCode> {
    let name = typed.trim();
    let length = name.chars().count();
    if length == 0 || length > MAXIMUM_NAME_LENGTH || name.chars().any(char::is_control) {
        return Err(ErrorCode::InvalidInput);
    }
    Ok(name.to_owned())
}

/// Begin the Setup of a fresh Core
///
/// Checks the Setup Code and returns the options for the passkey of the first User.
#[utoipa::path(
    post,
    path = "/setup/begin",
    security(()),
    request_body = BeginSetupRequest,
    responses(
        (status = 200, description = "Options for the passkey", body = PasskeyRegistration),
        (status = 400, description = "`invalid_input`", body = ErrorResponse),
        (status = 403, description = "`invalid_code`", body = ErrorResponse),
        (status = 409, description = "`setup_completed`", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database or no certificate of the Android App", body = ErrorResponse),
    )
)]
pub async fn begin_setup(
    State(state): State<AppState>,
    JsonBody(request): JsonBody<BeginSetupRequest>,
) -> Result<Json<PasskeyRegistration>, ErrorCode> {
    let name = user_name(&request.name)?;
    let passkeys = state.passkeys()?;
    let code_hash = OneTimeCode::from_typed(&request.code).hash();
    setup::check_code(&state.database, code_hash).await?;

    let user = RegisteringUser {
        id: UserId(uuid::Builder::from_random_bytes(rand::random()).into_uuid()),
        name,
        code_hash,
    };
    registration::begin(passkeys, &state.setup_ceremonies, user)
}

/// Complete the Setup
///
/// Creates the first User as Admin, the passkey and a Session for this device, and uses up the Setup Code.
#[utoipa::path(
    post,
    path = "/setup/complete",
    security(()),
    request_body = CompleteRegistrationRequest,
    responses(
        (status = 200, description = "The User exists and is signed in", body = SessionToken),
        (status = 400, description = "`invalid_input`, `unknown_ceremony` or `passkey_rejected`", body = ErrorResponse),
        (status = 403, description = "`invalid_code`: the code expired or was replaced in the meantime", body = ErrorResponse),
        (status = 409, description = "`setup_completed`", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database or no certificate of the Android App", body = ErrorResponse),
    )
)]
pub async fn complete_setup(
    State(state): State<AppState>,
    JsonBody(request): JsonBody<CompleteRegistrationRequest>,
) -> Result<Json<SessionToken>, ErrorCode> {
    let passkeys = state.passkeys()?;
    setup::ensure_open(&state.database).await?;
    let (user, credential) = registration::complete(passkeys, &state.setup_ceremonies, &request)?;
    let token = setup::complete(&state.database, &user, &credential, &request.device_name).await?;
    Ok(Json(SessionToken { token }))
}
