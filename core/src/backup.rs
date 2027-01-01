//! The Backup of the Private Cloud (ADR 0018). This module is what the Core does for it: it keeps the settings, sets the
//! secrets without ever reading them, and shows the results. The work is in the submodules, for the commands
//! `backup` and `restore`, which run in containers of their own.

mod disk;
pub mod dump;
mod healthchecks;
mod program;
pub mod repository;
pub mod restore;
mod s3;
pub mod service;
mod trial;

use serde::{Deserialize, Serialize};
use sqlx::types::{Json, Uuid};
use sqlx::{FromRow, Postgres, Transaction};
use utoipa::ToSchema;

use self::s3::ProviderError;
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

const SELECT_SETTINGS: &str =
    "SELECT enabled, run_interval AS interval, start_time, time_zone, keep_days, keep_weeks, keep_months,
            disk_enabled, s3_enabled
       FROM core.backup_settings";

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
    /// For this many days the last Backup of each day stays. All Backups of the last seven days stay in any case.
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
    /// A Backup would leave less than 10 % of the USB disk free, so none was written.
    #[error("the USB disk has too little free space")]
    DiskFull,
    /// The target cannot be reached, read or written, or it is full.
    #[error("the Backup target failed")]
    TargetFailed,
    /// The provider is switched on, but its last check failed.
    #[error("the last check of the provider failed")]
    ProviderNotChecked,
    /// The target holds Backups with another password.
    #[error("the Backup target has another password")]
    WrongPassword,
    /// The Backup succeeded, but the old ones could not be removed.
    #[error("the old Backups could not be removed")]
    CleanupFailed,
    /// The newest Backup of the target cannot be restored completely: it is damaged, or the target failed.
    #[error("the Backup cannot be restored completely")]
    NotRestorable,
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
            Self::DiskFull => "disk_full",
            Self::TargetFailed => "target_failed",
            Self::ProviderNotChecked => "provider_not_checked",
            Self::WrongPassword => "wrong_password",
            Self::CleanupFailed => "cleanup_failed",
            Self::NotRestorable => "not_restorable",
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
    /// The last trial restore: the service restores the newest Backup into a throw-away database, every week from the
    /// disk and every month from the provider.
    #[schema(required, format = DateTime)]
    last_trial_at: Option<String>,
    #[schema(required, format = DateTime)]
    last_trial_success_at: Option<String>,
    /// `null` if the last trial restore succeeded.
    #[schema(required)]
    trial_error: Option<BackupError>,
}

/// Why nobody can choose a disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum BackupDiskProblem {
    /// Only ext4 has owners and can be mounted at two places at once.
    NotExt4,
    /// The ID is missing, or another disk has the same.
    IdNotUnique,
}

/// A USB disk that is connected to the Pi, mounted or not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
struct BackupDisk {
    /// Unique only without a `problem`.
    id: String,
    /// The label of the file system, or the model.
    #[schema(example = "Backup")]
    name: String,
    bytes: i64,
    #[schema(example = "ext4")]
    file_system: String,
    /// `null` if the disk can be chosen.
    #[schema(required)]
    problem: Option<BackupDiskProblem>,
}

impl BackupDisk {
    fn can_be_chosen_as(&self, id: &str) -> bool {
        self.id == id && self.problem.is_none()
    }
}

/// Why the last request about the disk failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema, sqlx::Type, thiserror::Error)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
enum BackupDiskError {
    /// The program on the Pi that lists the disks does not answer.
    #[error("the disk helper does not answer")]
    NoAnswer,
    /// The disk was disconnected meanwhile.
    #[error("the wanted disk is not in the list any more")]
    NotListed,
    /// The Pi cannot mount the disk, or something else than a folder of the Backup is called `private-cloud` there.
    #[error("the Pi cannot prepare the folder on the wanted disk")]
    NotUsable,
}

impl BackupDiskError {
    /// Fixed identifier for the log.
    fn kind(self) -> &'static str {
        match self {
            Self::NoAnswer => "disk_no_answer",
            Self::NotListed => "disk_not_listed",
            Self::NotUsable => "disk_not_usable",
        }
    }
}

#[derive(Serialize, ToSchema, FromRow)]
struct ChosenBackupDisk {
    id: String,
    /// `null` if the disk was never connected since the choice.
    #[schema(required)]
    name: Option<String>,
    /// Whether it is in `disks` without a `problem`. If not, the Backup goes on by itself once that changes.
    is_connected: bool,
    /// After the choice or the last Backup. `null` if nobody could read it yet.
    #[schema(required)]
    free_bytes: Option<i64>,
}

/// The disks for the Backup, as the Pi listed them last.
#[derive(Serialize, ToSchema)]
struct BackupDiskChoice {
    disks: Vec<BackupDisk>,
    /// `null` until the Admin chooses one.
    #[schema(required)]
    chosen: Option<ChosenBackupDisk>,
    /// The Pi has not answered the last `choose_backup_disk` or `reload_backup_disks` yet. During a run it waits for the end.
    is_pending: bool,
    /// `null` if the last request succeeded or is pending.
    #[schema(required)]
    error: Option<BackupDiskError>,
}

/// Where the Backup leaves the house to. The folder belongs to the Backup alone.
#[derive(Serialize, Deserialize, ToSchema, FromRow)]
pub struct BackupProvider {
    /// `https://` with a host name and, if needed, a port.
    #[schema(example = "https://s3.example.com")]
    endpoint: String,
    region: String,
    bucket: String,
    /// Folder in the bucket, also with subfolders.
    #[schema(example = "private-cloud")]
    folder: String,
    access_key_id: String,
}

#[derive(Serialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
enum ProviderCheckState {
    /// The service has not finished it yet.
    Pending,
    Passed,
    Failed,
}

/// The last check of the provider.
#[derive(Serialize, ToSchema, FromRow)]
struct ProviderCheck {
    state: ProviderCheckState,
    /// `null` unless the check failed.
    #[schema(required)]
    error: Option<ProviderError>,
    /// Whether the bucket keeps deleted files. If it does not, a deleted Backup is gone, and the App warns. `null` unless
    /// the check passed.
    #[schema(required)]
    keeps_versions: Option<bool>,
    /// Whether the key can delete a kept file for good. If it can, an attacker on the Pi can too, and the App warns.
    /// `null` unless the check passed.
    #[schema(required)]
    key_deletes_versions: Option<bool>,
}

#[derive(Serialize, ToSchema)]
pub struct Backup {
    settings: BackupSettings,
    password: BackupPasswordState,
    /// Whether a USB disk is chosen and the Pi has prepared the folder on it. Without it that target cannot be switched on.
    disk_configured: bool,
    /// Missing in an older Core, where `deploy.sh` alone chooses the disk.
    disk_choice: Option<BackupDiskChoice>,
    /// Whether an address at Healthchecks is set. The address itself is never returned. Missing in an older Core.
    healthchecks_set: Option<bool>,
    /// A run is going on or about to start.
    is_running: bool,
    disk: BackupTargetStatus,
    /// `null` until the Admin enters one.
    #[schema(required)]
    provider: Option<BackupProvider>,
    /// `null` without a provider.
    #[schema(required)]
    provider_check: Option<ProviderCheck>,
    s3: BackupTargetStatus,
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
    let settings = sqlx::query_as(SELECT_SETTINGS)
        .fetch_one(&mut *transaction)
        .await?;
    let (password, healthchecks_set) =
        sqlx::query_as("SELECT password_state, healthchecks_set FROM core.backup_secrets")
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
    let provider: Option<BackupProvider> = sqlx::query_as(
        "SELECT s3_endpoint AS endpoint, s3_region AS region, s3_bucket AS bucket, s3_folder AS folder,
                s3_access_key_id AS access_key_id
           FROM core.backup_settings WHERE s3_endpoint IS NOT NULL",
    )
    .fetch_optional(&mut *transaction)
    .await?;
    // The result of an older request says nothing about the current provider.
    let provider_check = sqlx::query_as(
        "SELECT CASE WHEN NOT is_current THEN 'pending' WHEN s3_check_error IS NULL THEN 'passed' ELSE 'failed' END
                  AS state,
                CASE WHEN is_current THEN s3_check_error END AS error,
                CASE WHEN is_current THEN s3_keeps_versions END AS keeps_versions,
                CASE WHEN is_current THEN s3_key_deletes_versions END AS key_deletes_versions
           FROM core.backup_state, LATERAL (SELECT s3_checked_request IS NOT DISTINCT FROM s3_check_requested_at) AS _ (is_current)
          WHERE s3_check_requested_at IS NOT NULL",
    )
    .fetch_optional(&mut *transaction)
    .await?;
    Ok(Backup {
        provider,
        provider_check,
        s3: target_status(&mut transaction, "s3").await?,
        settings,
        password,
        disk_configured,
        disk_choice: Some(disk_choice(&mut transaction).await?),
        healthchecks_set: Some(healthchecks_set),
        is_running,
        disk: target_status(&mut transaction, "disk").await?,
    })
}

async fn disk_choice(
    transaction: &mut Transaction<'static, Postgres>,
) -> Result<BackupDiskChoice, BackupSettingsError> {
    let (Json(disks), is_pending, error) = sqlx::query_as(
        "SELECT disks, is_pending, CASE WHEN NOT is_pending THEN disk_request_error END
           FROM core.backup_state, LATERAL (SELECT disk_answered_request IS DISTINCT FROM disk_requested_at) AS _ (is_pending)",
    )
    .fetch_one(&mut **transaction)
    .await?;
    let chosen = sqlx::query_as(
        "SELECT chosen_disk_id AS id, chosen_disk_name AS name, chosen_disk_free_bytes AS free_bytes,
                disks @> jsonb_build_array(jsonb_build_object('id', chosen_disk_id, 'problem', NULL)) AS is_connected
           FROM core.backup_state WHERE chosen_disk_id IS NOT NULL",
    )
    .fetch_optional(&mut **transaction)
    .await?;
    Ok(BackupDiskChoice {
        disks,
        chosen,
        is_pending,
        error,
    })
}

async fn target_status(
    transaction: &mut Transaction<'static, Postgres>,
    target: &str,
) -> Result<BackupTargetStatus, BackupSettingsError> {
    Ok(sqlx::query_as(
        "SELECT to_char(last_run_at AT TIME ZONE 'UTC', $2) AS last_run_at,
                to_char(last_success_at AT TIME ZONE 'UTC', $2) AS last_success_at, error,
                to_char(last_trial_at AT TIME ZONE 'UTC', $2) AS last_trial_at,
                to_char(last_trial_success_at AT TIME ZONE 'UTC', $2) AS last_trial_success_at, trial_error
           FROM core.backup_targets WHERE target = $1",
    )
    .bind(target)
    .bind(TIMESTAMP_FORMAT)
    .fetch_one(&mut **transaction)
    .await?)
}

/// `NotReady` if the Backup would be on without a password or a target, or if a target is switched on that does not
/// work yet: a disk without a folder on the Pi, or a provider that did not pass its check.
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
                AND (NOT $2 OR disk_enabled OR disk_configured)
                AND (NOT $3 OR s3_enabled OR coalesce(s3_checked_request = s3_check_requested_at AND s3_check_error IS NULL, false))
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

/// The service checks the new provider before it uses it.
pub async fn change_provider(
    mut transaction: Transaction<'static, Postgres>,
    provider: &BackupProvider,
    secret_access_key: &str,
) -> Result<(), BackupSettingsError> {
    // The results of another place say nothing about this one.
    sqlx::query(
        "UPDATE core.backup_targets
            SET last_run_at = NULL, last_success_at = NULL, error = NULL, last_trial_at = NULL,
                last_trial_success_at = NULL, trial_error = NULL
           FROM core.backup_settings
          WHERE target = 's3' AND (s3_endpoint, s3_bucket, s3_folder) IS DISTINCT FROM ($1::text, $2::text, $3::text)",
    )
    .bind(&provider.endpoint)
    .bind(&provider.bucket)
    .bind(&provider.folder)
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "UPDATE core.backup_settings
            SET s3_endpoint = $1, s3_region = $2, s3_bucket = $3, s3_folder = $4, s3_access_key_id = $5",
    )
    .bind(&provider.endpoint)
    .bind(&provider.region)
    .bind(&provider.bucket)
    .bind(&provider.folder)
    .bind(&provider.access_key_id)
    .execute(&mut *transaction)
    .await?;
    sqlx::query("UPDATE core.backup_secrets SET s3_secret_access_key = $1")
        .bind(secret_access_key)
        .execute(&mut *transaction)
        .await?;
    request_provider_check(transaction).await
}

/// `None` removes the address. `Invalid` unless it is a plain `https` address.
pub async fn change_healthchecks(
    mut transaction: Transaction<'static, Postgres>,
    url: Option<&str>,
) -> Result<(), BackupSettingsError> {
    sqlx::query("UPDATE core.backup_secrets SET healthchecks_url = $1")
        .bind(url)
        .execute(&mut *transaction)
        .await?;
    Ok(transaction.commit().await?)
}

/// `NotReady` without a provider.
pub async fn check_provider(
    mut transaction: Transaction<'static, Postgres>,
) -> Result<(), BackupSettingsError> {
    let has_provider: bool =
        sqlx::query_scalar("SELECT s3_endpoint IS NOT NULL FROM core.backup_settings")
            .fetch_one(&mut *transaction)
            .await?;
    if !has_provider {
        return Err(BackupSettingsError::NotReady);
    }
    request_provider_check(transaction).await
}

async fn request_provider_check(
    mut transaction: Transaction<'static, Postgres>,
) -> Result<(), BackupSettingsError> {
    sqlx::query("UPDATE core.backup_state SET s3_check_requested_at = now()")
        .execute(&mut *transaction)
        .await?;
    Ok(transaction.commit().await?)
}

/// `Invalid` unless the last list has a disk with this ID that can be chosen. The disk helper checks it again.
pub async fn choose_disk(
    mut transaction: Transaction<'static, Postgres>,
    id: &str,
) -> Result<(), BackupSettingsError> {
    let Json(disks): Json<Vec<BackupDisk>> =
        sqlx::query_scalar("SELECT disks FROM core.backup_state")
            .fetch_one(&mut *transaction)
            .await?;
    if !disks.iter().any(|disk| disk.can_be_chosen_as(id)) {
        return Err(BackupSettingsError::Invalid);
    }
    sqlx::query("UPDATE core.backup_state SET disk_requested_at = now(), requested_disk_id = $1")
        .bind(id)
        .execute(&mut *transaction)
        .await?;
    Ok(transaction.commit().await?)
}

/// Changes nothing while the service still has a request: the answer to a choice brings a new list too.
pub async fn reload_disks(
    mut transaction: Transaction<'static, Postgres>,
) -> Result<(), BackupSettingsError> {
    sqlx::query(
        "UPDATE core.backup_state SET disk_requested_at = now(), requested_disk_id = NULL
          WHERE disk_answered_request IS NOT DISTINCT FROM disk_requested_at",
    )
    .execute(&mut *transaction)
    .await?;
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
