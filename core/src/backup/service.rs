//! The service behind the Backup, in a container of its own without an open port. The Core only leaves settings and
//! requests in the database; this loop picks them up.

use std::path::Path;
use std::time::Duration;

use sqlx::pool::PoolConnection;
use sqlx::postgres::{PgPoolOptions, Postgres};
use sqlx::types::Json;
use sqlx::{AssertSqlSafe, PgPool};

use super::dump::PostgresServer;
use super::healthchecks::{self, Signal};
use super::repository::{DiskFolder, Repository};
use super::s3::S3Access;
use super::{BackupDiskError, BackupError, BackupSettings, SELECT_SETTINGS, disk, dump, trial};
use crate::database::DatabaseError;

const POLL_INTERVAL: Duration = Duration::from_secs(5);
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(10);
/// The lock and the run itself
const MAXIMUM_CONNECTIONS: u32 = 3;
/// Any fixed number: Postgres gives this lock to one service at a time.
const SERVICE_LOCK: i64 = 0x6261_636b_7570;

const IS_RUN_DUE: &str = "SELECT enabled AND (
       coalesce(run_requested_at > coalesce(run_started_at, '-infinity'), false)
       OR coalesce(run_started_at, '-infinity') < core.last_planned_backup(now(), run_interval, start_time, time_zone))
  FROM core.backup_settings, core.backup_state";

/// Weekly from the disk, monthly from the provider, where a download can cost money. After a failure with the next run from
/// the disk, and after a week from the provider. Half a day less, because the runs do not take equally long.
const IS_TRIAL_DUE: &str = "SELECT coalesce(last_trial_at, '-infinity') <= now() - CASE
    WHEN target = 'disk' AND trial_error IS NOT NULL THEN interval '0'
    WHEN target = 'disk' OR trial_error IS NOT NULL THEN interval '6 days 12 hours'
    ELSE interval '29 days 12 hours' END
  FROM core.backup_targets WHERE target = $1";

/// An enabled target failed, or a trial restore of this run.
const HAS_RUN_FAILED: &str = "SELECT EXISTS (SELECT FROM core.backup_targets, core.backup_state
  WHERE CASE target WHEN 'disk' THEN $1 ELSE $2 END
    AND (error IS NOT NULL OR (trial_error IS NOT NULL AND last_trial_at >= run_started_at)))";

pub struct Service {
    pub database: PostgresServer,
    /// `None` without a place for a USB disk.
    pub disk: Option<DiskFolder>,
}

impl Service {
    /// Runs until the process ends. Without the database it waits.
    pub async fn run(&self) {
        let pool = PgPoolOptions::new()
            .max_connections(MAXIMUM_CONNECTIONS)
            .acquire_timeout(ACQUIRE_TIMEOUT)
            .connect_lazy_with(self.database.options());
        loop {
            // Returns only with an error, such as a restart of Postgres.
            if let Err(error) = self.serve(&pool).await {
                tracing::warn!(error_kind = error.kind(), "{error}");
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    async fn serve(&self, pool: &PgPool) -> Result<(), DatabaseError> {
        let mut lock = pool.acquire().await?;
        while !take_lock(&mut lock).await? {
            tokio::time::sleep(POLL_INTERVAL).await;
        }
        // Closes the connection at the end, and with it the lock.
        lock.close_on_drop();
        self.begin(pool).await?;
        tracing::info!("the Backup service is running");
        loop {
            self.report_disk(pool).await?;
            // Never during a run, so the disk changes only between two Backups.
            self.answer_disk_request(pool).await?;
            self.check_provider(pool).await?;
            // Also shows that the connection with the lock still exists.
            let is_due: bool = sqlx::query_scalar(IS_RUN_DUE).fetch_one(&mut *lock).await?;
            if is_due {
                self.back_up(pool).await?;
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// `deploy.sh` can choose the disk too, while the service runs. This reads only what the Pi wrote, never the disk.
    async fn report_disk(&self, pool: &PgPool) -> Result<(), DatabaseError> {
        let disks = disk::list();
        let chosen_id = disk::chosen_id();
        let name = disks
            .iter()
            .find(|disk| Some(&disk.id) == chosen_id.as_ref())
            .map(|disk| disk.name.clone());
        // The results of another disk say nothing about this one.
        sqlx::query(
            "UPDATE core.backup_targets
                SET last_run_at = NULL, last_success_at = NULL, error = NULL, last_trial_at = NULL,
                    last_trial_success_at = NULL, trial_error = NULL
               FROM core.backup_state
              WHERE target = 'disk' AND chosen_disk_id IS DISTINCT FROM $1",
        )
        .bind(&chosen_id)
        .execute(pool)
        .await?;
        sqlx::query(
            "UPDATE core.backup_state
                SET disk_configured = $1, disks = $2, chosen_disk_id = $3,
                    chosen_disk_name = coalesce($4, CASE WHEN chosen_disk_id = $3 THEN chosen_disk_name END),
                    chosen_disk_free_bytes = CASE WHEN chosen_disk_id = $3 THEN chosen_disk_free_bytes END
              WHERE (disk_configured, disks, chosen_disk_id) IS DISTINCT FROM ($1, $2, $3)",
        )
        .bind(self.disk.as_ref().is_some_and(disk::is_ready))
        .bind(Json(disks))
        .bind(&chosen_id)
        .bind(name)
        .execute(pool)
        .await?;
        Ok(())
    }

    /// Passes the wish of the Admin on to the Pi, if there is a new one.
    async fn answer_disk_request(&self, pool: &PgPool) -> Result<(), DatabaseError> {
        let request: Option<(String, Option<String>)> = sqlx::query_as(
            "SELECT disk_requested_at::text, requested_disk_id FROM core.backup_state
              WHERE disk_requested_at IS NOT NULL AND disk_answered_request IS DISTINCT FROM disk_requested_at",
        )
        .fetch_optional(pool)
        .await?;
        let Some((request, wanted_id)) = request else {
            return Ok(());
        };
        let result = match (&self.disk, &wanted_id) {
            (Some(disk), Some(id)) => disk::choose(id, disk).await,
            (Some(_), None) => disk::reload().await,
            (None, _) => Err(BackupDiskError::NoAnswer),
        };
        match result {
            Ok(()) => tracing::info!("the Pi answered a request about the disk"),
            Err(error) => tracing::warn!(error_kind = error.kind(), "{error}"),
        }
        self.report_disk(pool).await?;
        if wanted_id.is_some() && result.is_ok() {
            self.report_free_space(pool).await?;
        }
        sqlx::query(
            "UPDATE core.backup_state SET disk_answered_request = $1::timestamptz, disk_request_error = $2",
        )
        .bind(request)
        .bind(result.err())
        .execute(pool)
        .await?;
        Ok(())
    }

    /// Only right after the disk was used anyway: it mounts the disk.
    async fn report_free_space(&self, pool: &PgPool) -> Result<(), DatabaseError> {
        let Some(disk) = &self.disk else {
            return Ok(());
        };
        let free_bytes = disk.space().await.ok();
        sqlx::query("UPDATE core.backup_state SET chosen_disk_free_bytes = $1")
            .bind(free_bytes.and_then(|(_, free)| i64::try_from(free).ok()))
            .execute(pool)
            .await?;
        Ok(())
    }

    /// Repeats a run that broke off, but only once: a run that always breaks off must not go on all day.
    async fn begin(&self, pool: &PgPool) -> Result<(), DatabaseError> {
        for directory in [dump::DIRECTORY, trial::DIRECTORY] {
            let _ = dump::remove_directory(Path::new(directory));
        }
        disk::forget_requests();
        let was_interrupted: bool = sqlx::query_scalar(
            "SELECT coalesce(run_started_at > coalesce(run_finished_at, '-infinity'), false) FROM core.backup_state",
        )
        .fetch_one(pool)
        .await?;
        sqlx::query(
            "WITH interrupted AS (
               UPDATE core.backup_state
                  SET run_finished_at = now(),
                      run_requested_at = CASE
                        WHEN EXISTS (SELECT FROM core.backup_targets WHERE $1 IN (error, trial_error)) THEN run_requested_at
                        ELSE now() END
                WHERE run_started_at > coalesce(run_finished_at, '-infinity')
               RETURNING run_started_at
             )
             UPDATE core.backup_targets SET error = $1, last_run_at = run_started_at
               FROM interrupted, core.backup_settings
              WHERE CASE target WHEN 'disk' THEN disk_enabled ELSE s3_enabled END
                AND coalesce(last_run_at, '-infinity') < run_started_at",
        )
        .bind(BackupError::Interrupted)
        .execute(pool)
        .await?;
        if was_interrupted {
            healthchecks::ping(healthchecks::address(pool).await?, Signal::Failure).await;
        }
        Ok(())
    }

    /// Answers the request of the Admin, if there is a new one.
    async fn check_provider(&self, pool: &PgPool) -> Result<(), DatabaseError> {
        // Writing back the text of the time loses nothing: Postgres shows all of it.
        let request: Option<String> = sqlx::query_scalar(
            "SELECT s3_check_requested_at::text FROM core.backup_state
              WHERE s3_check_requested_at IS NOT NULL AND s3_checked_request IS DISTINCT FROM s3_check_requested_at",
        )
        .fetch_optional(pool)
        .await?;
        let Some(request) = request else {
            return Ok(());
        };
        let Some(access) = provider_access(pool).await? else {
            return Ok(());
        };
        let result = access.check().await;
        match &result {
            Ok(_) => tracing::info!("the provider passed its check"),
            Err(error) => tracing::warn!(error_kind = error.kind(), "{error}"),
        }
        let protection = result.as_ref().ok();
        sqlx::query(
            "UPDATE core.backup_state
                SET s3_checked_request = $1::timestamptz, s3_check_error = $2, s3_keeps_versions = $3,
                    s3_key_deletes_versions = $4",
        )
        .bind(request)
        .bind(result.as_ref().err())
        .bind(protection.map(|protection| protection.keeps_versions))
        .bind(protection.map(|protection| protection.key_deletes_versions))
        .execute(pool)
        .await?;
        Ok(())
    }

    /// The last check can have failed only because the connection was down.
    async fn check_provider_again(&self, pool: &PgPool) -> Result<(), DatabaseError> {
        sqlx::query(
            "UPDATE core.backup_state SET s3_check_requested_at = now()
              WHERE s3_check_error IS NOT NULL AND s3_checked_request = s3_check_requested_at",
        )
        .execute(pool)
        .await?;
        self.check_provider(pool).await
    }

    async fn back_up(&self, pool: &PgPool) -> Result<(), DatabaseError> {
        sqlx::query("UPDATE core.backup_state SET run_started_at = now()")
            .execute(pool)
            .await?;
        tracing::info!("a Backup starts");
        let healthchecks = healthchecks::address(pool).await?;
        // Beside the run, so that a Healthchecks that hangs does not delay the Backup.
        let started = tokio::spawn(healthchecks::ping(healthchecks.clone(), Signal::Start));
        let settings: BackupSettings = sqlx::query_as(SELECT_SETTINGS).fetch_one(pool).await?;
        let dumped = dump::write(pool, &self.database).await;
        let disk = match &self.disk {
            Some(disk) if settings.disk_enabled && dumped.is_ok() => {
                disk::check(disk).await.map(|()| disk)
            }
            _ => dumped.and(Err(BackupError::DiskMissing)),
        };
        self.report_disk(pool).await?;
        let room = match &disk {
            Ok(disk) if settings.disk_enabled => match dump::size() {
                Ok(bytes) => disk.check_free_space(bytes).await,
                Err(_) => Err(BackupError::DumpFailed),
            },
            _ => Ok(()),
        };
        let provider = if settings.s3_enabled {
            self.check_provider_again(pool).await?;
            checked_provider(pool).await?
        } else {
            None
        };
        let provider = dumped.and(provider.ok_or(BackupError::ProviderNotChecked));

        // Only a run that can write uses the password. From then on it stays: `core.confirm_backup_password` waits for this
        // row and then finds it in use.
        let is_password_needed = (settings.disk_enabled && disk.is_ok() && room.is_ok())
            || (settings.s3_enabled && provider.is_ok());
        let password: String = sqlx::query_scalar(
            "UPDATE core.backup_secrets SET password_in_use = password_in_use OR $1 RETURNING password",
        )
        .bind(is_password_needed)
        .fetch_one(pool)
        .await?;

        if settings.disk_enabled {
            let is_connected = disk.is_ok();
            let repository = disk.and_then(|disk| Repository::on_disk(disk, &password));
            match (room, repository) {
                (Err(BackupError::DiskFull), Ok(repository)) => {
                    if let Err(error) = repository.remove_old_without_room(&settings).await {
                        tracing::warn!(
                            backup_target = "disk",
                            error_kind = error.kind(),
                            "{error}"
                        );
                    }
                    record(pool, "disk", None, Err(BackupError::DiskFull)).await?;
                }
                (room, repository) => {
                    back_up_to(pool, "disk", room.and(repository), &settings).await?;
                }
            }
            if is_connected {
                self.report_free_space(pool).await?;
            }
        }
        if settings.s3_enabled {
            let repository = provider.map(|access| Repository::at_provider(&access, &password));
            back_up_to(pool, "s3", repository, &settings).await?;
        }
        let _ = dump::remove_directory(Path::new(dump::DIRECTORY));
        sqlx::query("UPDATE core.backup_state SET run_finished_at = now()")
            .execute(pool)
            .await?;
        tracing::info!("the Backup ended");
        let has_failed: bool = sqlx::query_scalar(HAS_RUN_FAILED)
            .bind(settings.disk_enabled)
            .bind(settings.s3_enabled)
            .fetch_one(pool)
            .await?;
        // The end never overtakes the start. The result is stored already.
        let _ = started.await;
        let signal = if has_failed {
            Signal::Failure
        } else {
            Signal::Success
        };
        healthchecks::ping(healthchecks, signal).await;
        Ok(())
    }
}

async fn take_lock(connection: &mut PoolConnection<Postgres>) -> Result<bool, DatabaseError> {
    Ok(sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(SERVICE_LOCK)
        .fetch_one(&mut **connection)
        .await?)
}

async fn provider_access(pool: &PgPool) -> Result<Option<S3Access>, DatabaseError> {
    Ok(sqlx::query_as(
        "SELECT s3_endpoint AS endpoint, s3_region AS region, s3_bucket AS bucket, s3_folder AS folder,
                s3_access_key_id AS access_key_id, s3_secret_access_key AS secret_access_key
           FROM core.backup_settings, core.backup_secrets WHERE s3_endpoint IS NOT NULL",
    )
    .fetch_optional(pool)
    .await?)
}

/// `None` if the last check of the current provider did not pass.
async fn checked_provider(pool: &PgPool) -> Result<Option<S3Access>, DatabaseError> {
    let access = provider_access(pool).await?;
    let is_checked: bool = sqlx::query_scalar(
        "SELECT coalesce(s3_checked_request = s3_check_requested_at AND s3_check_error IS NULL, false)
           FROM core.backup_state",
    )
    .fetch_one(pool)
    .await?;
    Ok(access.filter(|_| is_checked))
}

/// Old Backups go only after the new one is there. Then follows the trial restore, if it is time for one.
async fn back_up_to(
    pool: &PgPool,
    target: &'static str,
    repository: Result<Repository, BackupError>,
    settings: &BackupSettings,
) -> Result<(), DatabaseError> {
    let repository = match repository {
        Ok(repository) => repository,
        Err(error) => return record(pool, target, None, Err(error)).await,
    };
    let location = Some(repository.location());
    if let Err(error) = repository.back_up().await {
        return record(pool, target, location, Err(error)).await;
    }
    record(
        pool,
        target,
        location,
        repository.remove_old(settings).await,
    )
    .await?;
    if sqlx::query_scalar(IS_TRIAL_DUE)
        .bind(target)
        .fetch_one(pool)
        .await?
    {
        // If the Pi loses its power during the trial, the next start finds this.
        sqlx::query("UPDATE core.backup_targets SET trial_error = $2, last_trial_at = now() WHERE target = $1")
            .bind(target)
            .bind(BackupError::Interrupted)
            .execute(pool)
            .await?;
        record_trial(
            pool,
            target,
            repository.location(),
            trial::run(&repository).await,
        )
        .await?;
    }
    Ok(())
}

/// The Admin can replace the provider during a run. The result of the old one says nothing about the new one.
const IS_SAME_LOCATION: &str = "(target = 'disk' OR $3::text IS NULL
    OR $3 = (SELECT format('s3:%s/%s/%s', s3_endpoint, s3_bucket, s3_folder) FROM core.backup_settings))";

async fn record_trial(
    pool: &PgPool,
    target: &'static str,
    location: &str,
    result: Result<(), BackupError>,
) -> Result<(), DatabaseError> {
    let error = result.err();
    match error {
        None => tracing::info!(backup_target = target, "the trial restore succeeded"),
        Some(error) => {
            tracing::error!(backup_target = target, error_kind = error.kind(), "{error}");
        }
    }
    sqlx::query(AssertSqlSafe(format!(
        "UPDATE core.backup_targets
            SET trial_error = $2, last_trial_at = now(),
                last_trial_success_at = CASE WHEN $2::text IS NULL THEN now() ELSE last_trial_success_at END
          WHERE target = $1 AND {IS_SAME_LOCATION}"
    )))
    .bind(target)
    .bind(error)
    .bind(location)
    .execute(pool)
    .await?;
    Ok(())
}

/// After a failed cleanup the Backup itself is there.
async fn record(
    pool: &PgPool,
    target: &'static str,
    location: Option<&str>,
    result: Result<(), BackupError>,
) -> Result<(), DatabaseError> {
    let error = result.err();
    match error {
        None => tracing::info!(backup_target = target, "the target has a new Backup"),
        Some(error) => {
            tracing::error!(backup_target = target, error_kind = error.kind(), "{error}");
        }
    }
    sqlx::query(AssertSqlSafe(format!(
        "UPDATE core.backup_targets
            SET error = $2, last_run_at = run_started_at,
                last_success_at = CASE WHEN $4 THEN run_started_at ELSE last_success_at END
           FROM core.backup_state WHERE target = $1 AND {IS_SAME_LOCATION}"
    )))
    .bind(target)
    .bind(error)
    .bind(location)
    .bind(matches!(error, None | Some(BackupError::CleanupFailed)))
    .execute(pool)
    .await?;
    Ok(())
}
