//! The command line of the Core.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::process::ExitCode;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::signal::unix::{SignalKind, signal};

use crate::backup;
use crate::backup::restore::RestoreError;
use crate::backup::service::Service;
use crate::configuration::{self, ConfigurationError};
use crate::database::{self, Database, DatabaseError};
use crate::one_time_code::{self, OneTimeCode};
use crate::{api, logging, recovery, session, setup};

const SECONDS_PER_MINUTE: u64 = 60;
const SESSION_CLEANUP_INTERVAL: Duration = Duration::from_secs(60 * SECONDS_PER_MINUTE);
const LOGIN_ROLE_CHECK_INTERVAL: Duration = Duration::from_secs(5);
const DATABASE_COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
const HEALTHCHECK_TIMEOUT: Duration = Duration::from_secs(3);
/// Enough for the status line, the only part the health check reads.
const HEALTHCHECK_RESPONSE_LIMIT: u64 = 64;

/// The texts are fixed: they go to the log together with `kind`.
#[derive(Debug, thiserror::Error)]
enum CommandError {
    #[error(
        "usage: serve | migrate | setup-code | recovery-code <name> | healthcheck | backup | restore"
    )]
    Usage,
    #[error(transparent)]
    Configuration(#[from] ConfigurationError),
    #[error(transparent)]
    Database(#[from] DatabaseError),
    #[error(transparent)]
    Restore(#[from] RestoreError),
    #[error("the Setup is completed, so there is no Setup Code")]
    SetupCompleted,
    #[error("no User has exactly this name")]
    UnknownUser,
    #[error("the API cannot listen on CORE_LISTEN_ADDRESS")]
    Listen,
    #[error("the Core does not answer")]
    Unhealthy,
}

impl CommandError {
    fn kind(&self) -> &'static str {
        match self {
            Self::Usage => "usage",
            Self::Configuration(_) => "configuration",
            Self::Database(error) => error.kind(),
            Self::Restore(error) => error.kind(),
            Self::SetupCompleted => "setup_completed",
            Self::UnknownUser => "unknown_user",
            Self::Listen => "listen",
            Self::Unhealthy => "unhealthy",
        }
    }
}

pub async fn run(arguments: impl Iterator<Item = String>) -> ExitCode {
    if tracing::subscriber::set_global_default(logging::subscriber(std::io::stdout)).is_err() {
        return ExitCode::FAILURE;
    }
    // The default hook prints the panic message, which can contain content.
    std::panic::set_hook(Box::new(|panic| {
        let location = panic.location().map(ToString::to_string);
        tracing::error!(
            error_kind = "panic",
            source_location = location,
            "internal error"
        );
    }));

    match execute(arguments).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(error_kind = error.kind(), "{error}");
            ExitCode::FAILURE
        }
    }
}

async fn execute(arguments: impl Iterator<Item = String>) -> Result<(), CommandError> {
    let arguments: Vec<String> = arguments.collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["serve"] => serve().await,
        ["migrate"] => Ok(database::migrate(&configuration::owner_database_options()?).await?),
        ["setup-code"] => print_setup_code().await,
        ["recovery-code", user_name] => print_recovery_code(user_name).await,
        ["backup"] => run_backup_service().await,
        ["restore"] => restore_backup().await,
        ["healthcheck"] => healthcheck(configuration::listen_address()?).await,
        _ => Err(CommandError::Usage),
    }
}

async fn serve() -> Result<(), CommandError> {
    configuration::refuse_owner_database()?;
    let listen_address = configuration::listen_address()?;
    let database = Database::new(configuration::database_options()?);
    let passkeys = configuration::passkeys()?;
    let web_app = configuration::web_app()?;
    if passkeys.certificates().is_empty() {
        tracing::warn!(
            error_kind = "no_android_certificate",
            "no passkeys in the Android App without CORE_ANDROID_CERTIFICATE_FINGERPRINTS"
        );
    }
    let is_login_role_checked = match database.check_login_role().await {
        Ok(()) => true,
        Err(error) if error.is_refusal() => return Err(error.into()),
        // The Core starts without Postgres and reports that in its status.
        Err(error) => {
            tracing::warn!(error_kind = error.kind(), "{error}");
            false
        }
    };

    let terminated = termination()?;
    let listener = TcpListener::bind(listen_address)
        .await
        .map_err(|_| CommandError::Listen)?;
    tracing::info!("the Core is running");
    tokio::spawn(delete_expired_sessions_regularly(database.clone()));
    let server = axum::serve(listener, api::router(database.clone(), passkeys, web_app))
        .with_graceful_shutdown(terminated);
    tokio::select! {
        result = server => result.map_err(|_| CommandError::Listen),
        refusal = late_refusal(&database), if !is_login_role_checked => Err(refusal.into()),
    }
}

/// Ends when somebody stops the process. The first process of a container gets no such signal without a handler.
fn termination() -> Result<impl Future<Output = ()>, CommandError> {
    let mut terminate = signal(SignalKind::terminate()).map_err(|_| CommandError::Listen)?;
    Ok(async move {
        tokio::select! {
            _ = terminate.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
    })
}

/// Stops at once: a run that breaks off is repeated at the next start.
async fn run_backup_service() -> Result<(), CommandError> {
    let service = Service {
        database: configuration::backup_database()?,
        disk: configuration::backup_disk()?,
    };
    let terminated = termination()?;
    tokio::select! {
        () = service.run() => {}
        () = terminated => {}
    }
    Ok(())
}

async fn restore_backup() -> Result<(), CommandError> {
    let core = configuration::restored_database()?;
    let disk = configuration::backup_disk()?;
    Ok(backup::restore::run(&core, disk.as_ref()).await?)
}

/// Repeats the check of the login role until Postgres answers. Returns only if the role is refused.
async fn late_refusal(database: &Database) -> DatabaseError {
    loop {
        tokio::time::sleep(LOGIN_ROLE_CHECK_INTERVAL).await;
        match database.check_login_role().await {
            Ok(()) => std::future::pending().await,
            Err(error) if error.is_refusal() => return error,
            Err(_) => {} // already in the log; the status reports it too
        }
    }
}

/// The first time immediately. A failure is no reason to stop: the next run deletes the same Sessions.
async fn delete_expired_sessions_regularly(database: Database) {
    let mut interval = tokio::time::interval(SESSION_CLEANUP_INTERVAL);
    loop {
        interval.tick().await;
        let deletion = within(DATABASE_COMMAND_TIMEOUT, session::delete_expired(&database));
        if let Err(error) = deletion.await {
            tracing::warn!(error_kind = error.kind(), "{error}");
        }
    }
}

/// A database that hangs counts as not reachable.
async fn within<T>(
    timeout: Duration,
    work: impl Future<Output = Result<T, DatabaseError>>,
) -> Result<T, DatabaseError> {
    tokio::time::timeout(timeout, work)
        .await
        .unwrap_or(Err(DatabaseError::Connection))
}

async fn print_setup_code() -> Result<(), CommandError> {
    let mut owner = database::connect_as_owner(&configuration::owner_database_options()?).await?;
    let code = within(DATABASE_COMMAND_TIMEOUT, setup::issue_code(&mut owner))
        .await?
        .ok_or(CommandError::SetupCompleted)?;
    within(
        DATABASE_COMMAND_TIMEOUT,
        database::log_issued_code(&mut owner),
    )
    .await?;
    print_code(&code, "Setup Code");
    Ok(())
}

async fn print_recovery_code(user_name: &str) -> Result<(), CommandError> {
    let mut owner = database::connect_as_owner(&configuration::owner_database_options()?).await?;
    let code = within(
        DATABASE_COMMAND_TIMEOUT,
        recovery::issue_code(&mut owner, user_name),
    )
    .await?
    .ok_or(CommandError::UnknownUser)?;
    within(
        DATABASE_COMMAND_TIMEOUT,
        database::log_issued_code(&mut owner),
    )
    .await?;
    print_code(&code, "Recovery Code");
    tracing::info!("a Recovery Code was issued");
    Ok(())
}

/// The code goes only to the standard output of this command, never to the log of the running Core.
fn print_code(code: &OneTimeCode, kind: &str) {
    println!(
        "{code}\n{kind} for the Android App. Valid for {} minutes and one use. A new code replaces it.",
        one_time_code::VALIDITY.as_secs() / SECONDS_PER_MINUTE
    );
}

/// Asks the running Core for its status; the image contains no HTTP client.
async fn healthcheck(listen_address: SocketAddr) -> Result<(), CommandError> {
    match tokio::time::timeout(HEALTHCHECK_TIMEOUT, status_line(listen_address)).await {
        Ok(Ok(status_line)) if status_line.starts_with(b"HTTP/1.1 200 ") => Ok(()),
        _ => Err(CommandError::Unhealthy),
    }
}

async fn status_line(listen_address: SocketAddr) -> std::io::Result<Vec<u8>> {
    let local_ip = match listen_address.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => Ipv4Addr::LOCALHOST.into(),
        IpAddr::V6(ip) if ip.is_unspecified() => Ipv6Addr::LOCALHOST.into(),
        ip => ip,
    };
    let mut stream = TcpStream::connect((local_ip, listen_address.port())).await?;
    stream
        .write_all(b"GET /status HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await?;
    let mut response = Vec::new();
    stream
        .take(HEALTHCHECK_RESPONSE_LIMIT)
        .read_to_end(&mut response)
        .await?;
    Ok(response)
}
