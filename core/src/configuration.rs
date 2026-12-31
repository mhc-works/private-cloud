//! Configuration from environment variables. Errors name the variable, never its value.

use std::env::{self, VarError};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::str::FromStr;

use sqlx::postgres::PgConnectOptions;

use crate::backup::dump::PostgresServer;
use crate::backup::repository::DiskFolder;
use crate::passkey::Passkeys;
use crate::web_app::WebApp;

const DEFAULT_LISTEN_ADDRESS: SocketAddr =
    SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::UNSPECIFIED), 8080);

const OWNER_DATABASE_VARIABLE: &str = "CORE_MIGRATION_DATABASE_URL";

#[derive(Debug, thiserror::Error)]
#[error("{variable} is missing, invalid or not allowed for this command")]
pub struct ConfigurationError {
    variable: &'static str,
}

/// Login role of the Core, for `serve`.
pub fn database_options() -> Result<PgConnectOptions, ConfigurationError> {
    required("CORE_DATABASE_URL")
}

/// Role that owns the tables, for `migrate`, `setup-code` and `recovery-code`. `serve` never
/// has it: that keeps the API from creating codes.
pub fn owner_database_options() -> Result<PgConnectOptions, ConfigurationError> {
    required(OWNER_DATABASE_VARIABLE)
}

/// Role that reads everything, for `backup`.
pub fn backup_database() -> Result<PostgresServer, ConfigurationError> {
    required("CORE_BACKUP_DATABASE_URL")
}

/// The database that `restore` replaces.
pub fn restored_database() -> Result<PostgresServer, ConfigurationError> {
    required(OWNER_DATABASE_VARIABLE)
}

/// `CORE_BACKUP_FOLDER` is the folder on the USB disk; empty without one. `CORE_BACKUP_MOUNTS` is the directory above the
/// mount point of the disk.
pub fn backup_disk() -> Result<Option<DiskFolder>, ConfigurationError> {
    let variable = "CORE_BACKUP_FOLDER";
    let Some(folder) = optional(variable)?.filter(|folder| !folder.is_empty()) else {
        return Ok(None);
    };
    let mounts: PathBuf = required("CORE_BACKUP_MOUNTS")?;
    let folder = PathBuf::from(folder);
    if !folder.is_absolute() || folder == mounts || !folder.starts_with(&mounts) {
        return Err(ConfigurationError { variable });
    }
    Ok(Some(DiskFolder { folder, mounts }))
}

/// Fails if the environment of `serve` contains the access of the owner of the tables by mistake.
pub fn refuse_owner_database() -> Result<(), ConfigurationError> {
    match optional(OWNER_DATABASE_VARIABLE)? {
        Some(_) => Err(ConfigurationError {
            variable: OWNER_DATABASE_VARIABLE,
        }),
        None => Ok(()),
    }
}

pub fn listen_address() -> Result<SocketAddr, ConfigurationError> {
    let variable = "CORE_LISTEN_ADDRESS";
    match optional(variable)? {
        Some(address) => address.parse().map_err(|_| ConfigurationError { variable }),
        None => Ok(DEFAULT_LISTEN_ADDRESS),
    }
}

/// `CORE_RELYING_PARTY_ID` is the domain of the passkeys. `CORE_ANDROID_CERTIFICATE_FINGERPRINTS` lists the SHA-256
/// of the certificates that sign the Android App, separated by commas; without one only the Web App has passkeys.
pub fn passkeys() -> Result<Passkeys, ConfigurationError> {
    let relying_party_id = required("CORE_RELYING_PARTY_ID")?;
    let variable = "CORE_ANDROID_CERTIFICATE_FINGERPRINTS";
    let fingerprints = optional(variable)?.unwrap_or_default();
    let certificates = if fingerprints.trim().is_empty() {
        Ok(Vec::new())
    } else {
        fingerprints
            .split(',')
            .map(|fingerprint| fingerprint.trim().parse())
            .collect()
    };
    certificates
        .and_then(|certificates| Passkeys::new(&relying_party_id, certificates))
        .map_err(|_| ConfigurationError { variable })
}

/// `CORE_WEB_APP_FOLDER` holds the built Web App; the image of the Core sets it. Without it there is only the API.
pub fn web_app() -> Result<Option<WebApp>, ConfigurationError> {
    let variable = "CORE_WEB_APP_FOLDER";
    optional(variable)?
        .map(|folder| WebApp::load(Path::new(&folder)))
        .transpose()
        .map_err(|_| ConfigurationError { variable })
}

fn optional(variable: &'static str) -> Result<Option<String>, ConfigurationError> {
    match env::var(variable) {
        Ok(value) => Ok(Some(value)),
        Err(VarError::NotPresent) => Ok(None),
        Err(VarError::NotUnicode(_)) => Err(ConfigurationError { variable }),
    }
}

fn required<T: FromStr>(variable: &'static str) -> Result<T, ConfigurationError> {
    env::var(variable)
        .ok()
        .filter(|value| !value.is_empty())
        .and_then(|value| value.parse().ok())
        .ok_or(ConfigurationError { variable })
}
