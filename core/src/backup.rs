//! The Backup of the Private Cloud (ADR 0018). This module is what the Core does for it: it keeps the settings, sets the
//! secrets without ever reading them, and shows the results. The work is in the submodules, for the commands
//! `backup` and `restore`, which run in containers of their own.

mod dump;
mod program;
pub mod repository;
pub mod service;

use serde::{Deserialize, Serialize};
use sqlx::types::Uuid;
use sqlx::{FromRow, Postgres, Transaction};
use utoipa::ToSchema;

use crate::database::{Database, DatabaseError};
use crate::secret;
use crate::session::{TIMESTAMP_FORMAT, VerifiedSession};

/// SQLSTATE of a value that a check of the table refuses.
const CHECK_VIOLATION: &str = "23514";

#[derive(Debug, thiserror::Error)]
pub enum BackupSettingsError {
    #[error("the User is not the Admin")]
    AdminOnly,
    #[error("a value is not allowed")]
    Invalid,
    #[error("the Backup lacks something for this change")]
    NotReady,
    #[error(transparent)]
    Database(#[from] DatabaseError),
}

impl From<sqlx::Error> for BackupSettingsError {
    fn from(error: sqlx::Error) -> Self {
        match error {
            sqlx::Error::Database(error) if error.code().as_deref() == Some(CHECK_VIOLATION) => {
                Self::Invalid
            }
            error => Self::Database(error.into()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text")]
pub enum BackupInterval {
    #[serde(rename = "every_6_hours")]
    #[sqlx(rename = "every_6_hours")]
    Every6Hours,
    #[serde(rename = "every_12_hours")]
    #[sqlx(rename = "every_12_hours")]
    Every12Hours,
    #[sqlx(rename = "daily")]
    Daily,
    /// On Sunday
    #[sqlx(rename = "weekly")]
    Weekly,
}

#[derive(Serialize, Deserialize, ToSchema, FromRow)]
pub struct BackupSettings {
    enabled: bool,
    interval: BackupInterval,
    /// `HH:MM` in `time_zone`. The runs of a shorter interval follow from it.
    #[schema(example = "01:00")]
    start_time: String,
    /// Name in the IANA time zone database.
    #[schema(example = "Europe/Berlin")]
    time_zone: String,
    /// For this many days the last Backup of each day stays.
    #[schema(minimum = 1, maximum = 366)]
    keep_days: i32,
    #[schema(minimum = 0, maximum = 520)]
    keep_weeks: i32,
    #[schema(minimum = 0, maximum = 120)]
    keep_months: i32,
    /// Whether the Backup goes to the USB disk.
    disk_enabled: bool,
    /// Whether the Backup goes to the S3 provider.
    s3_enabled: bool,
}

#[derive(Serialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
enum BackupPasswordState {
    /// The Backup cannot be switched on.
    Missing,
    /// It can still be replaced.
    Confirmed,
    /// Backups are encrypted with it, so it cannot be replaced any more.
    InUse,
}

/// Why the last run for a target failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema, sqlx::Type, thiserror::Error)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum BackupError {
    /// The database could not be read completely.
    #[error("the dump of the database failed")]
    DumpFailed,
    /// The folder on the USB disk is not there: the disk is not connected, not mounted or not prepared.
    #[error("the Backup folder on the USB disk is missing")]
    DiskMissing,
    /// The target cannot be reached, read or written, or it is full.
    #[error("the Backup target failed")]
    TargetFailed,
    /// The target holds Backups with another password.
    #[error("the Backup target has another password")]
    WrongPassword,
    /// The Backup succeeded, but the old ones could not be removed.
    #[error("the old Backups could not be removed")]
    CleanupFailed,
    /// The Pi or the service stopped during the run.
    #[error("the last run was interrupted")]
    Interrupted,
}

impl BackupError {
    /// Fixed identifier for the log.
    pub fn kind(self) -> &'static str {
        match self {
            Self::DumpFailed => "dump_failed",
            Self::DiskMissing => "disk_missing",
            Self::TargetFailed => "target_failed",
            Self::WrongPassword => "wrong_password",
            Self::CleanupFailed => "cleanup_failed",
            Self::Interrupted => "interrupted",
        }
    }
}

#[derive(Serialize, ToSchema, FromRow)]
struct BackupTargetStatus {
    /// Start of the last run; `null` before the first.
    #[schema(required, format = DateTime)]
    last_run_at: Option<String>,
    /// Start of the last run that succeeded.
    #[schema(required, format = DateTime)]
    last_success_at: Option<String>,
    /// `null` if the last run succeeded.
    #[schema(required)]
    error: Option<BackupError>,
}

#[derive(Serialize, ToSchema)]
pub struct Backup {
    settings: BackupSettings,
    password: BackupPasswordState,
    /// Whether the Pi has a folder on a USB disk for the Backup. Without it that target cannot be switched on.
    disk_configured: bool,
    /// A run is going on or about to start.
    is_running: bool,
    disk: BackupTargetStatus,
}

/// The password of the Backup, shown only here.
#[derive(Serialize, ToSchema)]
pub struct NewBackupPassword {
    /// Names the password in `confirm_backup_password`.
    id: Uuid,
    password: String,
}

/// A transaction of the Admin. The policies of the tables refuse everybody else too, but only by hiding the rows.
pub async fn begin_as_admin(
    database: &Database,
    session: VerifiedSession,
) -> Result<Transaction<'static, Postgres>, BackupSettingsError> {
    let mut transaction = database.begin_for_user(session.user_id()).await?;
    let is_admin: bool = sqlx::query_scalar("SELECT core.is_admin()")
        .fetch_one(&mut *transaction)
        .await?;
    is_admin
        .then_some(transaction)
        .ok_or(BackupSettingsError::AdminOnly)
}

pub async fn show(
    mut transaction: Transaction<'static, Postgres>,
) -> Result<Backup, BackupSettingsError> {
    let settings = sqlx::query_as(
        "SELECT enabled, run_interval AS interval, start_time, time_zone, keep_days, keep_weeks, keep_months,
                disk_enabled, s3_enabled
           FROM core.backup_settings",
    )
    .fetch_one(&mut *transaction)
    .await?;
    let password = sqlx::query_scalar("SELECT password_state FROM core.backup_secrets")
        .fetch_one(&mut *transaction)
        .await?;
    let (disk_configured, is_running) = sqlx::query_as(
        "SELECT disk_configured,
                coalesce(run_requested_at > coalesce(run_started_at, '-infinity')
                         OR run_started_at > coalesce(run_finished_at, '-infinity'), false)
           FROM core.backup_state",
    )
    .fetch_one(&mut *transaction)
    .await?;
    Ok(Backup {
        settings,
        password,
        disk_configured,
        is_running,
        disk: target_status(&mut transaction, "disk").await?,
    })
}

async fn target_status(
    transaction: &mut Transaction<'static, Postgres>,
    target: &str,
) -> Result<BackupTargetStatus, BackupSettingsError> {
    Ok(sqlx::query_as(
        "SELECT to_char(last_run_at AT TIME ZONE 'UTC', $2) AS last_run_at,
                to_char(last_success_at AT TIME ZONE 'UTC', $2) AS last_success_at, error
           FROM core.backup_targets WHERE target = $1",
    )
    .bind(target)
    .bind(TIMESTAMP_FORMAT)
    .fetch_one(&mut **transaction)
    .await?)
}

/// `NotReady` if the Backup would be on without a password or a target, or if a target is switched on that the Pi has not.
pub async fn change_settings(
    mut transaction: Transaction<'static, Postgres>,
    settings: &BackupSettings,
) -> Result<(), BackupSettingsError> {
    let is_time_zone: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT FROM pg_timezone_names WHERE name = $1)")
            .bind(&settings.time_zone)
            .fetch_one(&mut *transaction)
            .await?;
    if !is_time_zone {
        return Err(BackupSettingsError::Invalid);
    }
    let is_ready: bool = sqlx::query_scalar(
        "SELECT (NOT $1 OR (password_state <> 'missing' AND ($2 OR $3)))
                AND (NOT $2 OR disk_enabled OR disk_configured) AND NOT $3
           FROM core.backup_settings, core.backup_secrets, core.backup_state",
    )
    .bind(settings.enabled)
    .bind(settings.disk_enabled)
    .bind(settings.s3_enabled)
    .fetch_one(&mut *transaction)
    .await?;
    if !is_ready {
        return Err(BackupSettingsError::NotReady);
    }
    sqlx::query(
        "UPDATE core.backup_settings
            SET enabled = $1, run_interval = $2, start_time = $3, time_zone = $4, keep_days = $5, keep_weeks = $6,
                keep_months = $7, disk_enabled = $8, s3_enabled = $9",
    )
    .bind(settings.enabled)
    .bind(settings.interval)
    .bind(&settings.start_time)
    .bind(&settings.time_zone)
    .bind(settings.keep_days)
    .bind(settings.keep_weeks)
    .bind(settings.keep_months)
    .bind(settings.disk_enabled)
    .bind(settings.s3_enabled)
    .execute(&mut *transaction)
    .await?;
    Ok(transaction.commit().await?)
}

/// Replaces a password that nobody confirmed. `NotReady` if Backups are encrypted with the current one.
pub async fn create_password(
    mut transaction: Transaction<'static, Postgres>,
) -> Result<NewBackupPassword, BackupSettingsError> {
    let is_in_use: bool =
        sqlx::query_scalar("SELECT password_state = 'in_use' FROM core.backup_secrets")
            .fetch_one(&mut *transaction)
            .await?;
    if is_in_use {
        return Err(BackupSettingsError::NotReady);
    }
    let created = NewBackupPassword {
        id: Uuid::from_u128(rand::random()),
        password: secret::random_token(),
    };
    sqlx::query(
        "UPDATE core.backup_secrets SET pending_password = $1, pending_password_id = $2, pending_since = now()",
    )
    .bind(&created.password)
    .bind(created.id)
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await?;
    Ok(created)
}

pub async fn confirm_password(
    mut transaction: Transaction<'static, Postgres>,
    id: Uuid,
) -> Result<(), BackupSettingsError> {
    let is_confirmed: bool = sqlx::query_scalar("SELECT core.confirm_backup_password($1)")
        .bind(id)
        .fetch_one(&mut *transaction)
        .await?;
    if !is_confirmed {
        return Err(BackupSettingsError::NotReady);
    }
    Ok(transaction.commit().await?)
}

/// A second request before the start changes nothing.
pub async fn request_run(
    mut transaction: Transaction<'static, Postgres>,
) -> Result<(), BackupSettingsError> {
    let is_enabled: bool = sqlx::query_scalar("SELECT enabled FROM core.backup_settings")
        .fetch_one(&mut *transaction)
        .await?;
    if !is_enabled {
        return Err(BackupSettingsError::NotReady);
    }
    sqlx::query("UPDATE core.backup_state SET run_requested_at = now()")
        .execute(&mut *transaction)
        .await?;
    Ok(transaction.commit().await?)
}
