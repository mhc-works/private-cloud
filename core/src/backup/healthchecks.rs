//! The signals to Healthchecks (ADR 0018): that a run starts, and that it succeeded or failed. Only the address and one of
//! the three words leave the house. Nothing here can fail the Backup.

use std::time::Duration;

use sqlx::PgPool;

use super::program;
use crate::database::DatabaseError;

const CONNECT_TIMEOUT_SECONDS: u32 = 5;
const REQUEST_TIMEOUT_SECONDS: u32 = 10;
/// Only if curl does not keep its own timeout.
const PROGRAM_TIMEOUT: Duration = Duration::from_secs(REQUEST_TIMEOUT_SECONDS as u64 + 5);
/// The one word of the log: never the address.
const UNREACHABLE: &str = "healthchecks_unreachable";

#[derive(Clone, Copy)]
pub enum Signal {
    Start,
    Success,
    Failure,
}

impl Signal {
    /// What follows the address.
    fn path(self) -> &'static str {
        match self {
            Self::Start => "/start",
            Self::Success => "",
            Self::Failure => "/fail",
        }
    }
}

/// `None` while the Admin has not entered one.
pub async fn address(pool: &PgPool) -> Result<Option<String>, DatabaseError> {
    Ok(
        sqlx::query_scalar("SELECT healthchecks_url FROM core.backup_secrets")
            .fetch_one(pool)
            .await?,
    )
}

/// Does nothing without an address. Redirects are not followed, and only a success of `https` counts.
pub async fn ping(address: Option<String>, signal: Signal) {
    let Some(address) = address else {
        return;
    };
    // The check of the table allows no character that needs escaping.
    let configuration = format!(
        r#"url = "{}{}"
proto = "=https"
globoff
silent
connect-timeout = {CONNECT_TIMEOUT_SECONDS}
max-time = {REQUEST_TIMEOUT_SECONDS}
output = "/dev/null"
write-out = "%{{http_code}}"
"#,
        address.trim_end_matches('/'),
        signal.path()
    );
    let mut curl = program::command("curl");
    curl.args(["--disable", "--config", "-"]);
    let output = program::run(&mut curl, &configuration, PROGRAM_TIMEOUT).await;
    if !output.is_success() || !output.text.starts_with('2') {
        tracing::warn!(
            error_kind = UNREACHABLE,
            "Healthchecks did not take the signal"
        );
    }
}
