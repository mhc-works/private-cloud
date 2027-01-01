//! Runs the programs of the image of the Backup: the tools of Postgres, restic and curl.

use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::process::Command;

/// Longer than the first upload of a large Backup, but a program that hangs does not stop the Backup for ever.
pub const LONG_TIMEOUT: Duration = Duration::from_secs(12 * 60 * 60);

const MARGIN_SECONDS: u32 = 5;

/// For a program with a timeout of its own, in case it does not keep it.
pub const fn timeout_beyond(own_timeout_seconds: u32) -> Duration {
    Duration::from_secs((own_timeout_seconds + MARGIN_SECONDS) as u64)
}

pub struct Output {
    /// `None` if a signal or the timeout ended the program, or if it could not start.
    pub exit_code: Option<i32>,
    pub text: String,
}

impl Output {
    pub fn is_success(&self) -> bool {
        self.exit_code == Some(0)
    }
}

/// The program sees only the environment that `command` sets. What it writes to its standard error is dropped: it can
/// contain addresses and content. Secrets go through the environment or `input`, never through an argument.
pub async fn run(command: &mut Command, input: &str, timeout: Duration) -> Output {
    let work = async {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            // A program that does not read its input is no error.
            let _ = stdin.write_all(input.as_bytes()).await;
        }
        child.wait_with_output().await
    };
    match tokio::time::timeout(timeout, work).await {
        Ok(Ok(output)) => Output {
            exit_code: output.status.code(),
            text: String::from_utf8_lossy(&output.stdout).into_owned(),
        },
        _ => Output {
            exit_code: None,
            text: String::new(),
        },
    }
}

/// With only the variables that a program needs to be found and to check certificates.
pub fn command(program: &str) -> Command {
    let mut command = Command::new(program);
    command.env_clear();
    for variable in ["PATH", "SSL_CERT_FILE"] {
        if let Some(value) = std::env::var_os(variable) {
            command.env(variable, value);
        }
    }
    command
}
