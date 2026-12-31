//! The way to the disk helper of the Pi (`deploy/disk/`, ADR 0018). The service can only read what the helper wrote and leave
//! a file with an ID. The helper decides whether the disk with this ID can be chosen, and systemd mounts it.

use std::path::Path;
use std::time::{Duration, SystemTime};

use super::repository::DiskFolder;
use super::{BackupDisk, BackupDiskError, BackupDiskProblem, BackupError};

/// The helper writes here. In the container it is read-only.
const STATE_DIRECTORY: &str = "/var/lib/private-cloud-disk";
/// Only for the requests of this service. Each change in it starts the helper.
const REQUEST_DIRECTORY: &str = "/var/lib/private-cloud-disk-backup-request";
/// The ID of the disk that the Admin wants. The helper reads no other request.
const CHOICE: &str = "choice";
const RELOAD: &str = "reload";
/// In the directory of the mounts. systemd touches it after it has prepared the folder on the chosen disk.
const FOLDER_READY: &str = "folder-ready";
const LOOK_INTERVAL: Duration = Duration::from_millis(250);
/// systemd misses a request that arrives while the helper still answers another one. So it is sent more than once.
const ATTEMPTS: u32 = 4;
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);
/// A disk that sleeps needs time to start, and systemd gives a mount 60 seconds.
const FOLDER_TIMEOUT: Duration = Duration::from_secs(90);

/// The disks of the last list of the helper.
pub fn list() -> Vec<BackupDisk> {
    let text = std::fs::read_to_string(Path::new(STATE_DIRECTORY).join("disks"));
    text.unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t').map(str::to_owned);
            Some(BackupDisk {
                id: fields.next()?,
                name: fields.next()?,
                bytes: fields.next()?.parse().ok()?,
                file_system: fields.next()?,
                problem: match fields.next()?.as_str() {
                    "ok" => None,
                    "not_ext4" => Some(BackupDiskProblem::NotExt4),
                    _ => Some(BackupDiskProblem::IdNotUnique),
                },
            })
        })
        .collect()
}

pub fn chosen_id() -> Option<String> {
    let device = std::fs::read_link(Path::new(STATE_DIRECTORY).join("device")).ok()?;
    Some(device.file_name()?.to_str()?.to_owned())
}

/// Whether systemd has prepared the folder since the last choice, and mounts it on demand. It never touches the disk.
pub fn is_ready(disk: &DiskFolder) -> bool {
    modified(&disk.mounts.join(FOLDER_READY)) >= chosen_at() && disk.is_set_up()
}

/// Before a Backup: whether the folder is ready and the disk is the only one with its ID. With a copy beside it, nobody knows
/// which of the two the Pi mounts. If the helper does not answer, its last list counts.
pub async fn check(disk: &DiskFolder) -> Result<(), BackupError> {
    let chosen_id = chosen_id();
    if chosen_id.is_some() {
        let _ = reload().await;
    }
    let is_listed = chosen_id.is_none_or(|id| list().iter().any(|disk| disk.can_be_chosen_as(&id)));
    if !is_listed || !is_ready(disk) {
        return Err(BackupError::DiskMissing);
    }
    disk.check()
}

/// Removes requests that an earlier process of the service left: they must not have an effect later.
pub fn forget_requests() {
    for name in [CHOICE, RELOAD] {
        let _ = std::fs::remove_file(Path::new(REQUEST_DIRECTORY).join(name));
    }
}

pub async fn reload() -> Result<(), BackupDiskError> {
    let earlier_list = listed_at();
    send(RELOAD, "", || listed_at() != earlier_list).await
}

/// Only between two Backups: systemd unmounts the former disk.
pub async fn choose(id: &str, disk: &DiskFolder) -> Result<(), BackupDiskError> {
    let (earlier_list, earlier_choice) = (listed_at(), chosen_at());
    let is_taken = || chosen_at() != earlier_choice && chosen_id().as_deref() == Some(id);
    let is_refused =
        || listed_at() != earlier_list && !list().iter().any(|disk| disk.can_be_chosen_as(id));
    send(CHOICE, id, || is_taken() || is_refused()).await?;
    if !is_taken() {
        return Err(BackupDiskError::NotListed);
    }
    let is_prepared = wait_until(FOLDER_TIMEOUT, || is_ready(disk)).await;
    if !is_prepared || disk.check().is_err() {
        return Err(BackupDiskError::NotUsable);
    }
    Ok(())
}

/// The request does not outlive its answer.
async fn send(
    name: &str,
    content: &str,
    is_answered: impl Fn() -> bool,
) -> Result<(), BackupDiskError> {
    let mut result = Err(BackupDiskError::NoAnswer);
    for _ in 0..ATTEMPTS {
        if std::fs::write(Path::new(REQUEST_DIRECTORY).join(name), content).is_err() {
            break;
        }
        if wait_until(ANSWER_TIMEOUT, &is_answered).await {
            result = Ok(());
            break;
        }
    }
    forget_requests();
    result
}

async fn wait_until(timeout: Duration, condition: impl Fn() -> bool) -> bool {
    let wait = async {
        while !condition() {
            tokio::time::sleep(LOOK_INTERVAL).await;
        }
    };
    tokio::time::timeout(timeout, wait).await.is_ok()
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).ok()?.modified().ok()
}

fn listed_at() -> Option<SystemTime> {
    modified(&Path::new(STATE_DIRECTORY).join("disks"))
}

fn chosen_at() -> Option<SystemTime> {
    modified(&Path::new(STATE_DIRECTORY).join("chosen"))
}
