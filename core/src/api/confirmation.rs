//! A fresh confirmation with the passkey, for changes that an unlocked phone in foreign hands must not allow.

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use sqlx::types::Uuid;
use utoipa::ToSchema;
use webauthn_rs_core::proto::AuthenticationState;

use super::sign_in::PasskeySignIn;
use super::{AppState, ErrorCode, ErrorResponse};
use crate::session::VerifiedSession;
use crate::sign_in::{self, SignInError};

/// Only the Session that began the confirmation can use it.
pub struct ConfirmationCeremony {
    session_id: Uuid,
    authentication: AuthenticationState,
}

/// The answer of the passkey to `begin_confirmation`. It counts for one change.
#[derive(Deserialize, ToSchema)]
pub struct PasskeyConfirmation {
    /// The value from `begin_confirmation`.
    ceremony: String,
    /// JSON text of the `AuthenticationResponseJSON`, unchanged from the device.
    answer: String,
}

/// Begin the confirmation of a change with the passkey
#[utoipa::path(
    post,
    path = "/confirmation/begin",
    responses(
        (status = 200, description = "Options for the passkey", body = PasskeySignIn),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database or no certificate of the Android App", body = ErrorResponse),
    )
)]
pub async fn begin_confirmation(
    State(state): State<AppState>,
    session: VerifiedSession,
) -> Result<Json<PasskeySignIn>, ErrorCode> {
    let (options, authentication) = PasskeySignIn::options(&state)?;
    let ceremony = state.confirmation_ceremonies.insert(ConfirmationCeremony {
        session_id: session.id(),
        authentication,
    });
    Ok(Json(PasskeySignIn { ceremony, options }))
}

impl PasskeyConfirmation {
    pub async fn check(&self, state: &AppState, session: VerifiedSession) -> Result<(), ErrorCode> {
        let passkeys = state.passkeys()?;
        let ceremony = state
            .confirmation_ceremonies
            .take(&self.ceremony)
            .filter(|ceremony| ceremony.session_id == session.id())
            .ok_or(ErrorCode::UnknownCeremony)?;
        sign_in::confirm(
            &state.database,
            passkeys,
            &ceremony.authentication,
            &self.answer,
            session,
        )
        .await
        .map_err(|error| match error {
            SignInError::Rejected => ErrorCode::ConfirmationRejected,
            SignInError::Database(error) => error.into(),
        })
    }
}
