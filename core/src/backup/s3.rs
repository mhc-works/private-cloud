//! The check of an S3 provider: does the Backup work there, and does the provider keep what somebody deletes? restic
//! cannot tell, so curl asks. It signs the requests, and gets everything through its standard input.

use std::time::Duration;

use serde::Serialize;
use utoipa::ToSchema;

use super::program;
use crate::secret;

const CONNECT_TIMEOUT_SECONDS: u32 = 10;
const REQUEST_TIMEOUT_SECONDS: u32 = 30;
/// Only if curl does not keep its own timeout.
const PROGRAM_TIMEOUT: Duration = Duration::from_secs(REQUEST_TIMEOUT_SECONDS as u64 + 5);
const VERSION_HEADER: &str = "x-amz-version-id";
/// The version of a file in a bucket that has stopped to keep versions.
const NO_VERSION: &str = "null";

/// The access to a provider. The checks of `core.backup_settings` allow only characters that need no escaping, except in
/// the secret.
#[derive(sqlx::FromRow)]
pub struct S3Access {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub folder: String,
    pub access_key_id: String,
    pub secret_access_key: String,
}

/// Why the Backup does not work with the provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema, sqlx::Type, thiserror::Error)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum ProviderError {
    /// The address or the region is wrong, or there is no connection.
    #[error("the provider does not answer as expected")]
    Unreachable,
    #[error("the provider has no such bucket")]
    UnknownBucket,
    /// The provider does not know the key, or its secret part is wrong.
    #[error("the provider rejects the key")]
    WrongKey,
    /// The key may not write, list, read or delete in the folder.
    #[error("the key lacks rights")]
    MissingRights,
}

impl ProviderError {
    /// Fixed identifier for the log.
    pub fn kind(self) -> &'static str {
        match self {
            Self::Unreachable => "provider_unreachable",
            Self::UnknownBucket => "provider_unknown_bucket",
            Self::WrongKey => "provider_wrong_key",
            Self::MissingRights => "provider_missing_rights",
        }
    }
}

/// Whether a deleted Backup stays recoverable.
pub struct DeletionProtection {
    pub keeps_versions: bool,
    pub key_deletes_versions: bool,
}

struct Answer {
    body: String,
    version_id: Option<String>,
}

impl S3Access {
    /// Writes, reads, lists and deletes a file, and then tries to delete its kept version for good.
    pub async fn check(&self) -> Result<DeletionProtection, ProviderError> {
        let content = secret::random_token();
        let file = format!(
            "{}/connection-check-{}",
            self.folder,
            secret::random_token()
        );
        let written = self.request("PUT", &file, Some(&content)).await?;
        if self.request("GET", &file, None).await?.body != content {
            return Err(ProviderError::Unreachable);
        }
        let list = format!(
            "?list-type=2&max-keys=1&prefix={}%2F",
            self.folder.replace('/', "%2F")
        );
        self.request("GET", &list, None).await?;
        self.request("DELETE", &file, None).await?;

        let Some(version_id) = written.version_id else {
            return Ok(DeletionProtection {
                keeps_versions: false,
                key_deletes_versions: false,
            });
        };
        let version = format!("{file}?versionId={version_id}");
        let key_deletes_versions = match self.request("DELETE", &version, None).await {
            Ok(_) => true,
            Err(ProviderError::MissingRights) => false,
            Err(error) => return Err(error),
        };
        Ok(DeletionProtection {
            keeps_versions: true,
            key_deletes_versions,
        })
    }

    /// `target` follows the name of the bucket in the address.
    async fn request(
        &self,
        method: &str,
        target: &str,
        content: Option<&str>,
    ) -> Result<Answer, ProviderError> {
        let secret = self
            .secret_access_key
            .replace('\\', r"\\")
            .replace('"', r#"\""#);
        let mut configuration = format!(
            r#"url = "{}/{}/{target}"
request = "{method}"
user = "{}:{secret}"
aws-sigv4 = "aws:amz:{}:s3"
proto = "=https"
globoff
silent
connect-timeout = {CONNECT_TIMEOUT_SECONDS}
max-time = {REQUEST_TIMEOUT_SECONDS}
write-out = "\n%{{http_code}} %header{{{VERSION_HEADER}}}"
"#,
            self.endpoint, self.bucket, self.access_key_id, self.region
        );
        if let Some(content) = content {
            configuration +=
                &format!("header = \"Content-Type: text/plain\"\ndata-raw = \"{content}\"\n");
        }
        let mut curl = program::command("curl");
        curl.args(["--disable", "--config", "-"]);
        let output = program::run(&mut curl, &configuration, PROGRAM_TIMEOUT).await;
        if !output.is_success() {
            return Err(ProviderError::Unreachable);
        }
        let (body, result) = output
            .text
            .rsplit_once('\n')
            .ok_or(ProviderError::Unreachable)?;
        let (status, version_id) = result.split_once(' ').ok_or(ProviderError::Unreachable)?;
        if !status.starts_with('2') {
            return Err(refusal(status, body));
        }
        let is_version = !version_id.is_empty()
            && version_id != NO_VERSION
            && version_id
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || "._-".contains(character));
        Ok(Answer {
            body: body.to_owned(),
            version_id: is_version.then(|| version_id.to_owned()),
        })
    }
}

fn refusal(status: &str, body: &str) -> ProviderError {
    let has_code = |code: &str| body.contains(&format!("<Code>{code}</Code>"));
    if has_code("NoSuchBucket") {
        ProviderError::UnknownBucket
    } else if status == "401" || has_code("InvalidAccessKeyId") || has_code("SignatureDoesNotMatch")
    {
        ProviderError::WrongKey
    } else if status == "403" {
        ProviderError::MissingRights
    } else {
        ProviderError::Unreachable
    }
}
