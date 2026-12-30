use axum::Json;
use axum::extract::State;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use webauthn_rs_core::proto::AuthenticationState;

use super::session::SessionToken;
use super::{AppState, ErrorCode, ErrorResponse, JsonBody};
use crate::session::DeviceName;
use crate::sign_in::{self, SignInError};

#[derive(Serialize, ToSchema)]
pub struct PasskeySignIn {
    /// Names this ceremony in the second step. Valid for five minutes and one use.
    pub ceremony: String,
    /// JSON text of the `PublicKeyCredentialRequestOptions`, for the Credential Manager of the device.
    pub options: String,
}

impl PasskeySignIn {
    pub fn options(state: &AppState) -> Result<(String, AuthenticationState), ErrorCode> {
        let (options, authentication) = state
            .passkeys()?
            .begin_authentication()
            .map_err(|_| ErrorCode::Internal)?;
        let options = serde_json::to_string(&options).map_err(|_| ErrorCode::Internal)?;
        Ok((options, authentication))
    }
}

#[derive(Deserialize, ToSchema)]
pub struct CompleteSignInRequest {
    /// The value from `begin_sign_in`.
    ceremony: String,
    /// JSON text of the `AuthenticationResponseJSON`, unchanged from the device.
    answer: String,
    /// Name for the device list, at most 64 characters. Control characters and outer spaces are removed.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    device_name: DeviceName,
}

impl From<SignInError> for ErrorCode {
    fn from(error: SignInError) -> Self {
        match error {
            SignInError::Rejected => Self::SignInRejected,
            SignInError::Database(error) => error.into(),
        }
    }
}

/// Begin the sign-in with an existing passkey
///
/// The options name neither a User nor passkeys: the device offers the passkeys that it holds for the domain.
#[utoipa::path(
    post,
    path = "/sign-in/begin",
    security(()),
    responses(
        (status = 200, description = "Options for the passkey", body = PasskeySignIn),
        (status = 503, description = "`unavailable`: no certificate of the Android App", body = ErrorResponse),
    )
)]
pub async fn begin_sign_in(
    State(state): State<AppState>,
) -> Result<Json<PasskeySignIn>, ErrorCode> {
    let (options, authentication) = PasskeySignIn::options(&state)?;
    let ceremony = state.sign_in_ceremonies.insert(authentication);
    Ok(Json(PasskeySignIn { ceremony, options }))
}

/// Complete the sign-in
///
/// Creates a Session for this device. A rejection never says why.
#[utoipa::path(
    post,
    path = "/sign-in/complete",
    security(()),
    request_body = CompleteSignInRequest,
    responses(
        (status = 200, description = "The User is signed in", body = SessionToken),
        (status = 400, description = "`invalid_input` or `unknown_ceremony`", body = ErrorResponse),
        (status = 401, description = "`sign_in_rejected`", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database or no certificate of the Android App", body = ErrorResponse),
    )
)]
pub async fn complete_sign_in(
    State(state): State<AppState>,
    JsonBody(request): JsonBody<CompleteSignInRequest>,
) -> Result<Json<SessionToken>, ErrorCode> {
    let passkeys = state.passkeys()?;
    let authentication = state
        .sign_in_ceremonies
        .take(&request.ceremony)
        .ok_or(ErrorCode::UnknownCeremony)?;
    let token = sign_in::complete(
        &state.database,
        passkeys,
        &authentication,
        &request.answer,
        &request.device_name,
    )
    .await?;
    Ok(Json(SessionToken { token }))
}
