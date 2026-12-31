//! A target of the Backup: a repository of restic, which encrypts everything with the password of the Backup.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use tokio::process::Command;

use super::BackupError;
use super::program::{self, LONG_TIMEOUT, Output};
use super::s3::S3Access;
use super::{BackupSettings, dump};

const CACHE_DIRECTORY: &str = "/var/lib/private-cloud-backup/cache";
/// All Backups belong together, whatever the container is called.
const HOST: &str = "private-cloud";
/// To read one small file. restic itself tries for much longer.
const OPEN_TIMEOUT: Duration = Duration::from_secs(60);
/// Of `2027-01-15T01:00`
const MINUTES_LENGTH: usize = 16;
/// The service keeps every Backup of this time, whatever the settings say: an older state that somebody restored, or a Core
/// that somebody took over, must not remove the good Backups with a new run (ADR 0018).
const ALWAYS_KEPT: &str = "7d";
/// See `man 5 proc_pid_mountinfo`.
const MOUNT_TABLE: &str = "/proc/self/mountinfo";
const MOUNT_POINT_FIELD: usize = 4;
const NO_REPOSITORY_EXIT_CODE: i32 = 10;
const WRONG_PASSWORD_EXIT_CODE: i32 = 12;
/// Of the file system of the USB disk, this share stays free for what else is on it.
const MINIMUM_FREE_PERCENT: u64 = 10;

/// The folder on the USB disk, and the directory in which the Pi mounts it.
#[derive(Clone)]
pub struct DiskFolder {
    pub folder: PathBuf,
    pub mounts: PathBuf,
}

impl DiskFolder {
    /// Whether the Pi mounts a disk here, now or on demand (ADR 0018). It reads only the table of mounts: to look at the
    /// folder itself again and again would keep the disk mounted for ever.
    pub fn is_set_up(&self) -> bool {
        let table = std::fs::read_to_string(MOUNT_TABLE).unwrap_or_default();
        table
            .lines()
            .filter_map(|line| line.split(' ').nth(MOUNT_POINT_FIELD).map(Path::new))
            .any(|mount_point| {
                self.folder.starts_with(mount_point)
                    && mount_point.starts_with(&self.mounts)
                    && mount_point != self.mounts
            })
    }

    /// Only a folder on another file system than the directory above it is on the disk. The service never creates it, so it
    /// never writes to the system disk instead. The `.` makes the Pi mount the disk: without it the answer is about the
    /// empty mount point.
    pub fn check(&self) -> Result<(), BackupError> {
        let device = |path| std::fs::metadata(path).map(|metadata| MetadataExt::dev(&metadata));
        match (device(self.folder.join(".")), device(self.mounts.clone())) {
            (Ok(folder), Ok(mounts)) if folder != mounts => Ok(()),
            _ => Err(BackupError::DiskMissing),
        }
    }

    /// The size of the file system that holds the folder, and what is free on it, in bytes. So it also works if only the
    /// folder is visible. Free is what the service may use, without the reserve of root. It mounts the disk.
    pub async fn space(&self) -> Result<(u64, u64), BackupError> {
        let mut stat = program::command("stat");
        // Blocks, available blocks and the size of a block
        stat.args(["-f", "-c", "%b %a %S"])
            .arg(self.folder.join("."));
        let output = program::run(&mut stat, "", OPEN_TIMEOUT).await;
        let numbers: Vec<u64> = output
            .text
            .split_whitespace()
            .filter_map(|number| number.parse().ok())
            .collect();
        let &[blocks, available_blocks, block_size] = numbers.as_slice() else {
            return Err(BackupError::TargetFailed);
        };
        Ok((blocks * block_size, available_blocks * block_size))
    }

    /// Whether the disk keeps its free share after a Backup of `bytes`.
    pub async fn check_free_space(&self, bytes: u64) -> Result<(), BackupError> {
        let (size, free) = self.space().await?;
        (bytes <= room(size, free))
            .then_some(())
            .ok_or(BackupError::DiskFull)
    }
}

/// How many bytes the Backup may still write to a disk with these bytes in total and free.
fn room(size: u64, free: u64) -> u64 {
    free.saturating_sub(size / 100 * MINIMUM_FREE_PERCENT)
}

/// The name of the newest Backup, for restic
pub const NEWEST: &str = "latest";

/// A Backup in a repository.
#[derive(Deserialize)]
pub struct StoredBackup {
    pub id: String,
    time: String,
}

impl StoredBackup {
    /// restic writes `2027-01-15T01:00:03.123456789Z`. The service has no other time zone.
    pub fn time_text(&self) -> String {
        let minutes: String = self.time.chars().take(MINUTES_LENGTH).collect();
        format!("{} UTC", minutes.replace('T', " "))
    }
}

pub struct Repository {
    location: String,
    /// `None` at the provider.
    disk: Option<DiskFolder>,
    environment: Vec<(&'static str, String)>,
}

impl Repository {
    pub fn on_disk(disk: &DiskFolder, password: &str) -> Result<Self, BackupError> {
        disk.check()?;
        let mut repository = Self::new(disk.folder.to_string_lossy().into_owned(), password);
        repository.disk = Some(disk.clone());
        Ok(repository)
    }

    pub fn at_provider(access: &S3Access, password: &str) -> Self {
        let location = format!("s3:{}/{}/{}", access.endpoint, access.bucket, access.folder);
        let mut repository = Self::new(location, password);
        repository.environment.extend([
            ("AWS_ACCESS_KEY_ID", access.access_key_id.clone()),
            ("AWS_SECRET_ACCESS_KEY", access.secret_access_key.clone()),
            ("AWS_DEFAULT_REGION", access.region.clone()),
        ]);
        repository
    }

    fn new(location: String, password: &str) -> Self {
        Self {
            environment: vec![
                ("RESTIC_REPOSITORY", location.clone()),
                ("RESTIC_PASSWORD", password.to_owned()),
                ("RESTIC_CACHE_DIR", CACHE_DIRECTORY.to_owned()),
            ],
            location,
            disk: None,
        }
    }

    pub fn location(&self) -> &str {
        &self.location
    }

    fn restic(&self, arguments: &[&str]) -> Command {
        let mut command = program::command("restic");
        command
            .envs(self.environment.iter().map(|(name, value)| (name, value)))
            // The check of the provider uses the same form of address.
            .args(["--quiet", "--option", "s3.bucket-lookup=path"])
            .args(arguments);
        command
    }

    async fn run(&self, arguments: &[&str]) -> Output {
        program::run(&mut self.restic(arguments), "", LONG_TIMEOUT).await
    }

    async fn run_successfully(&self, arguments: &[&str]) -> Result<Output, BackupError> {
        let output = self.run(arguments).await;
        match output.exit_code {
            Some(0) => Ok(output),
            Some(WRONG_PASSWORD_EXIT_CODE) => Err(BackupError::WrongPassword),
            _ => Err(BackupError::TargetFailed),
        }
    }

    /// `false` if the target has no repository.
    async fn open(&self) -> Result<bool, BackupError> {
        let mut open = self.restic(&["cat", "config", "--no-lock"]);
        match program::run(&mut open, "", OPEN_TIMEOUT).await.exit_code {
            Some(0) => Ok(true),
            Some(NO_REPOSITORY_EXIT_CODE) => Ok(false),
            Some(WRONG_PASSWORD_EXIT_CODE) => Err(BackupError::WrongPassword),
            _ => Err(BackupError::TargetFailed),
        }
    }

    /// Creates the repository if the target has none.
    async fn prepare(&self) -> Result<(), BackupError> {
        if !self.open().await? {
            self.run_successfully(&["init"]).await?;
        }
        // Only this service writes here, and it runs once at a time: every lock is left over from a run that broke off.
        self.run_successfully(&["unlock", "--remove-all"]).await?;
        Ok(())
    }

    /// Adds the dump that `dump::write` left.
    pub async fn back_up(&self) -> Result<(), BackupError> {
        self.prepare().await?;
        self.run_successfully(&["backup", "--host", HOST, dump::DIRECTORY])
            .await?;
        Ok(())
    }

    /// Oldest first. Without a lock, like `restore`: reading must also work if a run broke off or the target is read-only.
    pub async fn stored_backups(&self) -> Result<Vec<StoredBackup>, BackupError> {
        if !self.open().await? {
            return Ok(Vec::new());
        }
        let output = self
            .run_successfully(&["snapshots", "--no-lock", "--json", "--host", HOST])
            .await?;
        let mut stored_backups: Vec<StoredBackup> =
            serde_json::from_str(&output.text).map_err(|_| BackupError::TargetFailed)?;
        stored_backups.sort_by(|left, right| left.time.cmp(&right.time));
        Ok(stored_backups)
    }

    /// Writes the files of a Backup below `directory` and returns where they are. restic checks each against its hash.
    pub async fn restore(&self, backup_id: &str, directory: &Path) -> Result<PathBuf, BackupError> {
        let directory_text = directory.to_string_lossy();
        self.run_successfully(&[
            "restore",
            backup_id,
            "--no-lock",
            "--host",
            HOST,
            "--target",
            &directory_text,
        ])
        .await
        .map_err(|_| BackupError::NotRestorable)?;
        Ok(directory.join(dump::DIRECTORY.trim_start_matches('/')))
    }

    /// Checks that nothing is missing, without reading all of the content.
    pub async fn check_structure(&self) -> Result<(), BackupError> {
        self.run_successfully(&["check"]).await.map(|_| ())
    }

    /// For a disk without room for a new Backup: removes old ones, but creates no repository.
    pub async fn remove_old_without_room(
        &self,
        settings: &BackupSettings,
    ) -> Result<(), BackupError> {
        if !self.open().await? {
            return Ok(());
        }
        self.run_successfully(&["unlock", "--remove-all"]).await?;
        self.remove_old(settings).await
    }

    /// Removes the Backups that the settings do not keep. To free space in a file that a kept Backup shares, restic first
    /// writes that part again. On the disk this may not use the share that stays free.
    // shortcut: without room such space stays used until a later run has room again.
    pub async fn remove_old(&self, settings: &BackupSettings) -> Result<(), BackupError> {
        let rewritable_bytes = match &self.disk {
            Some(disk) => {
                let (size, free) = disk.space().await.map_err(|_| BackupError::CleanupFailed)?;
                Some(room(size, free).to_string())
            }
            None => None,
        };
        let days = settings.keep_days.to_string();
        let weeks = settings.keep_weeks.to_string();
        let months = settings.keep_months.to_string();
        let mut arguments = vec![
            "forget",
            "--prune",
            "--group-by=",
            "--keep-within",
            ALWAYS_KEPT,
            "--keep-daily",
            &days,
            "--keep-weekly",
            &weeks,
            "--keep-monthly",
            &months,
        ];
        if let Some(bytes) = &rewritable_bytes {
            arguments.extend(["--max-repack-size", bytes]);
        }
        self.run_successfully(&arguments)
            .await
            .map(|_| ())
            .map_err(|_| BackupError::CleanupFailed)
    }
}

#[cfg(test)]
mod tests {
    use super::room;

    #[test]
    fn a_tenth_of_the_disk_stays_free() {
        assert_eq!(room(1000, 101), 1);
        assert_eq!(room(1000, 100), 0);
        assert_eq!(room(1000, 5), 0);
        // Enough is free now. Only the size of the dump decides.
        let free = 500;
        assert!(400 <= room(1000, free));
        assert!(401 > room(1000, free));
    }
}
