//! The Backup, only for the Admin. A change can carry a fresh confirmation with the passkey.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use sqlx::types::Uuid;
use utoipa::ToSchema;

use super::confirmation::PasskeyConfirmation;
use super::{AppState, ErrorCode, ErrorResponse, JsonBody};
use crate::backup::{
    self, Backup, BackupProvider, BackupSettings, BackupSettingsError, NewBackupPassword,
};
use crate::session::VerifiedSession;

impl From<BackupSettingsError> for ErrorCode {
    fn from(error: BackupSettingsError) -> Self {
        match error {
            BackupSettingsError::AdminOnly => Self::AdminOnly,
            BackupSettingsError::Invalid => Self::InvalidInput,
            BackupSettingsError::NotReady => Self::BackupNotReady,
            BackupSettingsError::Database(error) => error.into(),
        }
    }
}

#[derive(Deserialize, ToSchema)]
pub struct ChangeBackupSettingsRequest {
    /// Without it the Core checks only the Admin.
    confirmation: Option<PasskeyConfirmation>,
    settings: BackupSettings,
}

#[derive(Deserialize, ToSchema)]
pub struct CreateBackupPasswordRequest {
    /// Without it the Core checks only the Admin.
    confirmation: Option<PasskeyConfirmation>,
}

#[derive(Deserialize, ToSchema)]
pub struct ConfirmBackupPasswordRequest {
    /// Without it the Core checks only the Admin.
    confirmation: Option<PasskeyConfirmation>,
    /// The value from `create_backup_password`.
    password_id: Uuid,
}

#[derive(Deserialize, ToSchema)]
pub struct ChooseBackupDiskRequest {
    /// From `disk_choice.disks` of `get_backup`.
    id: String,
}

#[derive(Deserialize, ToSchema)]
pub struct ChangeBackupProviderRequest {
    /// Without it the Core checks only the Admin.
    confirmation: Option<PasskeyConfirmation>,
    provider: BackupProvider,
    /// The secret part of the key. No operation ever returns it.
    secret_access_key: String,
}

#[derive(Deserialize, ToSchema)]
pub struct ChangeBackupHealthchecksRequest {
    /// Without it the Core checks only the Admin.
    confirmation: Option<PasskeyConfirmation>,
    /// `https://` with a host and, if needed, a port and a path, up to 500 characters. No user, query or fragment.
    /// `null` removes the address. No operation ever returns it.
    url: Option<String>,
}

/// Settings and state of the Backup
///
/// Never contains a secret.
#[utoipa::path(
    get,
    path = "/backup",
    responses(
        (status = 200, description = "The Backup", body = Backup),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 403, description = "`admin_only`", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database", body = ErrorResponse),
    )
)]
pub async fn get_backup(
    State(state): State<AppState>,
    session: VerifiedSession,
) -> Result<Json<Backup>, ErrorCode> {
    let transaction = backup::begin_as_admin(&state.database, session).await?;
    Ok(Json(backup::show(transaction).await?))
}

/// Change the settings of the Backup
///
/// They apply to the next run. After switching the Backup on, the first run starts within a minute.
#[utoipa::path(
    put,
    path = "/backup/settings",
    request_body = ChangeBackupSettingsRequest,
    responses(
        (status = 204, description = "The settings are changed"),
        (status = 400, description = "`invalid_input` or `unknown_ceremony`", body = ErrorResponse),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 403, description = "`admin_only` or `confirmation_rejected`", body = ErrorResponse),
        (status = 409, description = "`backup_not_ready`: it would be on without a confirmed password or without a target, no USB disk is chosen and prepared, or the provider has not passed its check", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database or no certificate of the Android App", body = ErrorResponse),
    )
)]
pub async fn change_backup_settings(
    State(state): State<AppState>,
    session: VerifiedSession,
    JsonBody(request): JsonBody<ChangeBackupSettingsRequest>,
) -> Result<StatusCode, ErrorCode> {
    let transaction = begin_change(&state, session, request.confirmation.as_ref()).await?;
    backup::change_settings(transaction, &request.settings).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Create the password of the Backup
///
/// The answer is the only place that ever shows it. It does not count until the Admin has stored it and confirms that
/// with `confirm_backup_password` within 15 minutes.
#[utoipa::path(
    post,
    path = "/backup/password",
    request_body = CreateBackupPasswordRequest,
    responses(
        (status = 200, description = "The new password", body = NewBackupPassword),
        (status = 400, description = "`invalid_input` or `unknown_ceremony`", body = ErrorResponse),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 403, description = "`admin_only` or `confirmation_rejected`", body = ErrorResponse),
        (status = 409, description = "`backup_not_ready`: Backups are encrypted with the current password", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database or no certificate of the Android App", body = ErrorResponse),
    )
)]
pub async fn create_backup_password(
    State(state): State<AppState>,
    session: VerifiedSession,
    JsonBody(request): JsonBody<CreateBackupPasswordRequest>,
) -> Result<Json<NewBackupPassword>, ErrorCode> {
    let transaction = begin_change(&state, session, request.confirmation.as_ref()).await?;
    Ok(Json(backup::create_password(transaction).await?))
}

/// Confirm that the password of the Backup is stored
#[utoipa::path(
    post,
    path = "/backup/password/confirm",
    request_body = ConfirmBackupPasswordRequest,
    responses(
        (status = 204, description = "The Backup uses this password"),
        (status = 400, description = "`invalid_input` or `unknown_ceremony`", body = ErrorResponse),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 403, description = "`admin_only` or `confirmation_rejected`", body = ErrorResponse),
        (status = 409, description = "`backup_not_ready`: a newer password replaced it, it is older than 15 minutes, or Backups are encrypted with the current one", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database or no certificate of the Android App", body = ErrorResponse),
    )
)]
pub async fn confirm_backup_password(
    State(state): State<AppState>,
    session: VerifiedSession,
    JsonBody(request): JsonBody<ConfirmBackupPasswordRequest>,
) -> Result<StatusCode, ErrorCode> {
    let transaction = begin_change(&state, session, request.confirmation.as_ref()).await?;
    backup::confirm_password(transaction, request.password_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Choose the USB disk of the Backup
///
/// The Pi prepares its folder on the disk within a minute, or after the run that is going on, and changes nothing else
/// there. `get_backup` shows the result in `disk_choice`. The Backups on the former disk stay there.
#[utoipa::path(
    put,
    path = "/backup/disk",
    request_body = ChooseBackupDiskRequest,
    responses(
        (status = 204, description = "The choice is requested"),
        (status = 400, description = "`invalid_input`: the last list has no disk with this ID that can be chosen", body = ErrorResponse),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 403, description = "`admin_only`", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database", body = ErrorResponse),
    )
)]
pub async fn choose_backup_disk(
    State(state): State<AppState>,
    session: VerifiedSession,
    JsonBody(request): JsonBody<ChooseBackupDiskRequest>,
) -> Result<StatusCode, ErrorCode> {
    let transaction = backup::begin_as_admin(&state.database, session).await?;
    backup::choose_disk(transaction, &request.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// List the USB disks of the Pi again
///
/// `get_backup` shows the new list in `disk_choice`. It does not touch the disks.
#[utoipa::path(
    post,
    path = "/backup/disks/reload",
    responses(
        (status = 204, description = "The list is requested"),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 403, description = "`admin_only`", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database", body = ErrorResponse),
    )
)]
pub async fn reload_backup_disks(
    State(state): State<AppState>,
    session: VerifiedSession,
) -> Result<StatusCode, ErrorCode> {
    let transaction = backup::begin_as_admin(&state.database, session).await?;
    backup::reload_disks(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Set the S3 provider and its key
///
/// The service checks it within a minute, as after `check_backup_provider`. A provider that is switched on stays so, but
/// gets no Backup until the check passes.
#[utoipa::path(
    put,
    path = "/backup/provider",
    request_body = ChangeBackupProviderRequest,
    responses(
        (status = 204, description = "The provider is set, and its check is requested"),
        (status = 400, description = "`invalid_input`, also without `https`, or `unknown_ceremony`", body = ErrorResponse),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 403, description = "`admin_only` or `confirmation_rejected`", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database or no certificate of the Android App", body = ErrorResponse),
    )
)]
pub async fn change_backup_provider(
    State(state): State<AppState>,
    session: VerifiedSession,
    JsonBody(request): JsonBody<ChangeBackupProviderRequest>,
) -> Result<StatusCode, ErrorCode> {
    let transaction = begin_change(&state, session, request.confirmation.as_ref()).await?;
    backup::change_provider(transaction, &request.provider, &request.secret_access_key).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Check the connection to the S3 provider
///
/// The service writes, reads and deletes a test file and tries whether the key can delete it for good. `get_backup` shows
/// the result in `provider_check`. During a run the check waits for its end.
#[utoipa::path(
    post,
    path = "/backup/provider/check",
    responses(
        (status = 204, description = "The check is requested"),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 403, description = "`admin_only`", body = ErrorResponse),
        (status = 409, description = "`backup_not_ready`: there is no provider", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database", body = ErrorResponse),
    )
)]
pub async fn check_backup_provider(
    State(state): State<AppState>,
    session: VerifiedSession,
) -> Result<StatusCode, ErrorCode> {
    let transaction = backup::begin_as_admin(&state.database, session).await?;
    backup::check_provider(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Set or remove the address at Healthchecks
///
/// With an address the service reports there that a run starts, and then that it succeeded or failed. It sends nothing else.
#[utoipa::path(
    put,
    path = "/backup/healthchecks",
    request_body = ChangeBackupHealthchecksRequest,
    responses(
        (status = 204, description = "The address is set or removed"),
        (status = 400, description = "`invalid_input`, also without `https`, or `unknown_ceremony`", body = ErrorResponse),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 403, description = "`admin_only` or `confirmation_rejected`", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database or no certificate of the Android App", body = ErrorResponse),
    )
)]
pub async fn change_backup_healthchecks(
    State(state): State<AppState>,
    session: VerifiedSession,
    JsonBody(request): JsonBody<ChangeBackupHealthchecksRequest>,
) -> Result<StatusCode, ErrorCode> {
    let transaction = begin_change(&state, session, request.confirmation.as_ref()).await?;
    backup::change_healthchecks(transaction, request.url.as_deref()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Back up now
///
/// The run starts within a minute, or after the one that is going on. `get_backup` shows its result.
#[utoipa::path(
    post,
    path = "/backup/run",
    responses(
        (status = 204, description = "The run is requested"),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 403, description = "`admin_only`", body = ErrorResponse),
        (status = 409, description = "`backup_not_ready`: the Backup is off", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database", body = ErrorResponse),
    )
)]
pub async fn run_backup(
    State(state): State<AppState>,
    session: VerifiedSession,
) -> Result<StatusCode, ErrorCode> {
    let transaction = backup::begin_as_admin(&state.database, session).await?;
    backup::request_run(transaction).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// First the role, then the passkey if the client sent an answer of it: nobody else gets as far as the ceremony.
async fn begin_change(
    state: &AppState,
    session: VerifiedSession,
    confirmation: Option<&PasskeyConfirmation>,
) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, ErrorCode> {
    if let Some(confirmation) = confirmation {
        drop(backup::begin_as_admin(&state.database, session).await?);
        confirmation.check(state, session).await?;
    }
    Ok(backup::begin_as_admin(&state.database, session).await?)
}
