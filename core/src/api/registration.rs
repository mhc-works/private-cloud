//! The two steps of a passkey registration, as Setup and recovery offer them.

use axum::Json;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use webauthn_rs_core::proto::{Credential, RegistrationState};

use super::ErrorCode;
use crate::ceremony::CeremonyStore;
use crate::passkey::Passkeys;
use crate::registration::RegisteringUser;
use crate::session::DeviceName;

pub struct RegistrationCeremony {
    user: RegisteringUser,
    registration: RegistrationState,
}

#[derive(Serialize, ToSchema)]
pub struct PasskeyRegistration {
    /// Names this ceremony in the second step. Valid for five minutes and one use.
    ceremony: String,
    /// JSON text of the `PublicKeyCredentialCreationOptions`, for the Credential Manager of the device.
    options: String,
}

#[derive(Deserialize, ToSchema)]
pub struct CompleteRegistrationRequest {
    /// The value from the first step.
    ceremony: String,
    /// JSON text of the `RegistrationResponseJSON`, unchanged from the device.
    answer: String,
    /// Name for the device list, at most 64 characters. Control characters and outer spaces are removed.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub device_name: DeviceName,
}

pub fn begin(
    passkeys: &Passkeys,
    ceremonies: &CeremonyStore<RegistrationCeremony>,
    user: RegisteringUser,
) -> Result<Json<PasskeyRegistration>, ErrorCode> {
    let (options, registration) = passkeys
        .begin_registration(user.id, &user.name)
        .map_err(|_| ErrorCode::Internal)?;
    let options = serde_json::to_string(&options).map_err(|_| ErrorCode::Internal)?;
    let ceremony = ceremonies.insert(RegistrationCeremony { user, registration });
    Ok(Json(PasskeyRegistration { ceremony, options }))
}

/// Uses up the ceremony and checks the passkey.
pub fn complete(
    passkeys: &Passkeys,
    ceremonies: &CeremonyStore<RegistrationCeremony>,
    request: &CompleteRegistrationRequest,
) -> Result<(RegisteringUser, Credential), ErrorCode> {
    let RegistrationCeremony { user, registration } = ceremonies
        .take(&request.ceremony)
        .ok_or(ErrorCode::UnknownCeremony)?;
    let credential = passkeys
        .complete_registration(&request.answer, &registration)
        .map_err(|_| ErrorCode::PasskeyRejected)?;
    Ok((user, credential))
}
