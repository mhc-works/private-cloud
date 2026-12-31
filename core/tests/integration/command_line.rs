use std::net::{Ipv4Addr, SocketAddr};
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::Command;
use tokio::task::JoinHandle;

use crate::http::{ANDROID_FINGERPRINT, RELYING_PARTY_ID};
use crate::postgres::{TestDatabase, UnsupportedServer, retry};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(20);
const DATABASE_URL: &str = "CORE_DATABASE_URL";
const MIGRATION_DATABASE_URL: &str = "CORE_MIGRATION_DATABASE_URL";
const LISTEN_ADDRESS: &str = "CORE_LISTEN_ADDRESS";
const RELYING_PARTY: (&str, &str) = ("CORE_RELYING_PARTY_ID", RELYING_PARTY_ID);
const FINGERPRINTS: &str = "CORE_ANDROID_CERTIFICATE_FINGERPRINTS";
const CERTIFICATES: (&str, &str) = (FINGERPRINTS, ANDROID_FINGERPRINT);

fn core(arguments: &[&str], environment: &[(&str, &str)]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_private-cloud-core"));
    command
        .args(arguments)
        .env_clear()
        .envs(environment.iter().copied())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

/// Runs a command to its end and returns its success and everything it printed.
async fn run(arguments: &[&str], environment: &[(&str, &str)]) -> (bool, String) {
    let output = tokio::time::timeout(COMMAND_TIMEOUT, core(arguments, environment).output())
        .await
        .expect("the command did not end")
        .unwrap();
    let printed = [output.stdout, output.stderr].concat();
    (output.status.success(), String::from_utf8(printed).unwrap())
}

/// Checks the error kind, and that neither the URL nor a part of it is printed.
async fn assert_fails(arguments: &[&str], environment: &[(&str, &str)], error_kind: &str) {
    let (success, printed) = run(arguments, environment).await;
    assert!(!success);
    let last_line = printed.lines().last().unwrap();
    let last_event: Value = serde_json::from_str(last_line).unwrap();
    assert_eq!(last_event["error_kind"], error_kind, "{printed}");
    for secret in ["postgres://", "only-for-tests", "SECRET", "127.0.0.1"] {
        assert!(!printed.contains(secret), "{printed}");
    }
}

/// Issues a code as the Admin does on the Pi: on the command line.
async fn issue_code(test_database: &TestDatabase, arguments: &[&str]) -> String {
    let (success, printed) = run(
        arguments,
        &[(MIGRATION_DATABASE_URL, &test_database.admin_url())],
    )
    .await;
    assert!(success, "{printed}");
    printed.lines().next().unwrap().to_owned()
}

pub async fn issue_setup_code(test_database: &TestDatabase) -> String {
    issue_code(test_database, &["setup-code"]).await
}

pub async fn issue_recovery_code(test_database: &TestDatabase, user_name: &str) -> String {
    issue_code(test_database, &["recovery-code", user_name]).await
}

/// Checks the form of the code, and that the table holds exactly one row with its hash.
async fn assert_stores_only_the_hash(test_database: &TestDatabase, table: &str, code: &str) {
    let groups: Vec<&str> = code.split('-').collect();
    assert_eq!(groups.len(), 3, "{code}");
    assert!(groups.iter().all(|group| group.len() == 4), "{code}");
    let stores_only_the_hash: bool = test_database
        .fetch_as_admin(&format!(
            "SELECT count(*) = 1 AND bool_and(code_hash = sha256('{}')) FROM {table}",
            groups.concat()
        ))
        .await;
    assert!(stores_only_the_hash);
}

/// An address on which nothing listens.
async fn free_address() -> SocketAddr {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    listener.local_addr().unwrap()
}

#[tokio::test]
async fn migrate_then_serve_then_healthcheck() {
    let test_database = TestDatabase::empty().await;
    for _ in 0..2 {
        let (success, printed) = run(
            &["migrate"],
            &[(MIGRATION_DATABASE_URL, &test_database.admin_url())],
        )
        .await;
        assert!(success, "{printed}");
    }

    let address = free_address().await;
    let listen_address = address.to_string();
    let login_url = test_database.login_url();
    let environment = [
        (DATABASE_URL, login_url.as_str()),
        (LISTEN_ADDRESS, &listen_address),
        RELYING_PARTY,
        CERTIFICATES,
    ];
    let mut server = core(&["serve"], &environment).spawn().unwrap();
    let mut log = BufReader::new(server.stdout.take().unwrap()).lines();
    let first_line = log.next_line().await.unwrap().unwrap();
    assert!(first_line.contains("the Core is running"), "{first_line}");

    let (healthy, printed) = run(&["healthcheck"], &[(LISTEN_ADDRESS, &listen_address)]).await;
    assert!(healthy, "{printed}");
    log.next_line().await.unwrap().unwrap(); // the request of the health check

    let mut connection = TcpStream::connect(address).await.unwrap();
    connection
        .write_all(b"GET /status?a=SECRET HTTP/1.1\r\nHost: SECRET\r\nX-Header: SECRET\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    let mut response = String::new();
    connection.read_to_string(&mut response).await.unwrap();
    assert!(
        response.ends_with(r#"{"status":"ok","database":"reachable","setup":"open"}"#),
        "{response}"
    );
    let request_line = log.next_line().await.unwrap().unwrap();
    assert!(
        request_line.contains(r#""route":"/status""#),
        "{request_line}"
    );
    assert!(!request_line.contains("SECRET"), "{request_line}");
}

#[tokio::test]
async fn healthcheck_fails_when_the_core_does_not_run() {
    let address = free_address().await.to_string();
    assert_fails(&["healthcheck"], &[(LISTEN_ADDRESS, &address)], "unhealthy").await;
}

#[tokio::test]
async fn serve_refuses_a_superuser() {
    let url = TestDatabase::migrated().await.admin_url();
    assert_fails(
        &["serve"],
        &[(DATABASE_URL, &url), RELYING_PARTY],
        "superuser_role",
    )
    .await;
}

/// With this access the API could create codes.
#[tokio::test]
async fn serve_refuses_the_access_of_the_owner_of_the_tables() {
    let test_database = TestDatabase::migrated().await;
    let environment = [
        (DATABASE_URL, &*test_database.login_url()),
        (MIGRATION_DATABASE_URL, &*test_database.admin_url()),
        RELYING_PARTY,
        CERTIFICATES,
    ];
    assert_fails(&["serve"], &environment, "configuration").await;
}

#[tokio::test]
async fn serve_refuses_a_role_that_cannot_switch() {
    let url = TestDatabase::migrated().await.login_url_without_switch();
    assert_fails(
        &["serve"],
        &[(DATABASE_URL, &url), RELYING_PARTY],
        "role_cannot_switch",
    )
    .await;
}

#[tokio::test]
async fn serve_refuses_an_old_postgres() {
    let server = UnsupportedServer::start().await;
    assert_fails(
        &["serve"],
        &[(DATABASE_URL, &server.admin_url()), RELYING_PARTY],
        "postgres_too_old",
    )
    .await;
}

#[tokio::test]
async fn invalid_configuration_is_named_without_its_value() {
    let invalid_url = "postgres://core:SECRET@127.0.0.1:port/core";
    assert_fails(&["serve"], &[], "configuration").await;
    assert_fails(&["serve"], &[(DATABASE_URL, invalid_url)], "configuration").await;
    assert_fails(&["migrate"], &[], "configuration").await;
    assert_fails(
        &["migrate"],
        &[(MIGRATION_DATABASE_URL, invalid_url)],
        "configuration",
    )
    .await;
    assert_fails(
        &["healthcheck"],
        &[(LISTEN_ADDRESS, "SECRET")],
        "configuration",
    )
    .await;
}

#[tokio::test]
async fn unknown_command_prints_the_usage() {
    assert_fails(&["SECRET"], &[], "usage").await;
}

#[tokio::test]
async fn migrate_names_the_kind_of_a_database_error() {
    let test_database = TestDatabase::empty().await;
    let unreachable_url = format!("postgres://core:SECRET@{}/core", free_address().await);
    for (url, error_kind) in [
        (unreachable_url, "connection"),
        (
            test_database.login_url_with_password("SECRET"),
            "authentication",
        ),
        (test_database.login_url(), "migration"), // the login role must not create anything
    ] {
        assert_fails(&["migrate"], &[(MIGRATION_DATABASE_URL, &url)], error_kind).await;
    }
}

/// The Core also starts without Postgres. An occupied address then ends it, so the test sees its whole log.
#[tokio::test]
async fn serve_only_warns_when_postgres_does_not_answer() {
    let occupied = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let listen_address = occupied.local_addr().unwrap().to_string();
    let test_database = TestDatabase::migrated().await;
    for (url, error_kind) in [
        (
            format!("postgres://core:SECRET@{}/core", free_address().await),
            "connection",
        ),
        (
            test_database.login_url_with_password("SECRET"),
            "authentication",
        ),
    ] {
        let environment = [
            (DATABASE_URL, url.as_str()),
            (LISTEN_ADDRESS, &listen_address),
            RELYING_PARTY,
            CERTIFICATES,
        ];
        assert_fails(&["serve"], &environment, "listen").await;
        let (_, printed) = run(&["serve"], &environment).await;
        let warning: Value = serde_json::from_str(printed.lines().next().unwrap()).unwrap();
        assert_eq!(
            (&warning["level"], &warning["error_kind"]),
            (&"WARN".into(), &error_kind.into())
        );
    }
}

/// Makes the Postgres of the tests reachable at `address`, as if it had only just started.
async fn start_late_postgres(address: SocketAddr, postgres_port: u16) -> JoinHandle<()> {
    let listener = TcpListener::bind(address).await.unwrap();
    tokio::spawn(async move {
        loop {
            let (mut client, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let mut postgres = TcpStream::connect((Ipv4Addr::LOCALHOST, postgres_port))
                    .await
                    .unwrap();
                let _ = tokio::io::copy_bidirectional(&mut client, &mut postgres).await;
            });
        }
    })
}

#[tokio::test]
async fn serve_refuses_a_superuser_also_when_postgres_starts_later() {
    let test_database = TestDatabase::migrated().await;
    let postgres_address = free_address().await;
    let postgres_port = test_database.port();
    let url = test_database.admin_url().replace(
        &format!(":{postgres_port}/"),
        &format!(":{}/", postgres_address.port()),
    );
    let listen_address = free_address().await.to_string();
    let environment = [
        (DATABASE_URL, url.as_str()),
        (LISTEN_ADDRESS, &listen_address),
        RELYING_PARTY,
        CERTIFICATES,
    ];
    let mut server = core(&["serve"], &environment).spawn().unwrap();
    let mut log = BufReader::new(server.stdout.take().unwrap()).lines();
    while !log
        .next_line()
        .await
        .unwrap()
        .unwrap()
        .contains("the Core is running")
    {}

    let postgres = start_late_postgres(postgres_address, postgres_port).await;
    let refusal = async {
        let mut last_line = String::new();
        while let Some(line) = log.next_line().await.unwrap() {
            last_line = line;
        }
        last_line
    };
    let last_line = tokio::time::timeout(COMMAND_TIMEOUT, refusal)
        .await
        .unwrap();
    assert!(last_line.contains("superuser_role"), "{last_line}");
    assert!(!server.wait().await.unwrap().success());
    postgres.abort();
}

#[tokio::test]
async fn serve_refuses_invalid_passkey_configuration() {
    let url = TestDatabase::migrated().await.login_url();
    let database = (DATABASE_URL, url.as_str());
    assert_fails(&["serve"], &[database, CERTIFICATES], "configuration").await;
    for relying_party_id in [
        "",
        "SECRET.example.org",
        "https://example.org",
        "example.org/SECRET",
        "example.org:443",
        "127.0.0.1",
    ] {
        let environment = [database, (RELYING_PARTY.0, relying_party_id), CERTIFICATES];
        assert_fails(&["serve"], &environment, "configuration").await;
    }
    let too_long = format!("{ANDROID_FINGERPRINT}:20");
    let list_with_gap = format!("{ANDROID_FINGERPRINT},,{ANDROID_FINGERPRINT}");
    for fingerprints in ["SECRET", "00:01", "0", &too_long, &list_with_gap] {
        let environment = [database, RELYING_PARTY, (FINGERPRINTS, fingerprints)];
        assert_fails(&["serve"], &environment, "configuration").await;
    }
}

#[tokio::test]
async fn serve_refuses_a_folder_without_the_web_app() {
    let url = TestDatabase::migrated().await.login_url();
    let environment = [
        (DATABASE_URL, url.as_str()),
        RELYING_PARTY,
        CERTIFICATES,
        ("CORE_WEB_APP_FOLDER", "/missing"),
    ];
    assert_fails(&["serve"], &environment, "configuration").await;
}

#[tokio::test]
async fn serve_warns_without_a_certificate() {
    let occupied = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let listen_address = occupied.local_addr().unwrap().to_string();
    let url = TestDatabase::migrated().await.login_url();
    let environment = [
        (DATABASE_URL, url.as_str()),
        (LISTEN_ADDRESS, &listen_address),
        RELYING_PARTY,
    ];
    let (_, printed) = run(&["serve"], &environment).await;
    let warning: Value = serde_json::from_str(printed.lines().next().unwrap()).unwrap();
    assert_eq!(warning["error_kind"], "no_android_certificate");
}

#[tokio::test]
async fn setup_code_is_printed_once_and_stored_only_as_hash() {
    let test_database = TestDatabase::migrated().await;
    let code = issue_setup_code(&test_database).await;
    assert_stores_only_the_hash(&test_database, "core.setup_code", &code).await;
}

#[tokio::test]
async fn setup_code_is_refused_after_the_setup() {
    let test_database = TestDatabase::migrated().await;
    test_database.complete_setup_as_admin().await;
    assert_fails(
        &["setup-code"],
        &[(MIGRATION_DATABASE_URL, &test_database.admin_url())],
        "setup_completed",
    )
    .await;
    let codes: i64 = test_database
        .fetch_as_admin("SELECT count(*) FROM core.setup_code")
        .await;
    assert_eq!(codes, 0);
}

#[tokio::test]
async fn setup_code_names_the_kind_of_a_database_error() {
    let url = format!("postgres://core:SECRET@{}/core", free_address().await);
    assert_fails(
        &["setup-code"],
        &[(MIGRATION_DATABASE_URL, &url)],
        "connection",
    )
    .await;
    assert_fails(&["setup-code"], &[], "configuration").await;
}

#[tokio::test]
async fn new_recovery_code_replaces_the_old_one_and_is_stored_only_as_hash() {
    let test_database = TestDatabase::migrated().await;
    test_database.complete_setup_as_admin().await;
    let replaced = issue_recovery_code(&test_database, "Ada").await;
    let code = issue_recovery_code(&test_database, "Ada").await;
    assert_ne!(code, replaced);
    assert_stores_only_the_hash(&test_database, "core.recovery_codes", &code).await;
    let belongs_to_ada_for_15_minutes: bool = test_database
        .fetch_as_admin(
            "SELECT users.name = 'Ada'
                    AND expires_at BETWEEN now() + interval '14 minutes' AND now() + interval '15 minutes'
               FROM core.recovery_codes JOIN core.users ON users.id = user_id",
        )
        .await;
    assert!(belongs_to_ada_for_15_minutes);
}

#[tokio::test]
async fn recovery_code_needs_the_exact_name_of_a_user() {
    let test_database = TestDatabase::migrated().await;
    test_database.complete_setup_as_admin().await;
    let owner_url = test_database.admin_url();
    let environment = [(MIGRATION_DATABASE_URL, owner_url.as_str())];
    for unknown_name in ["SECRET", "ada", " Ada", "Ad_", ""] {
        assert_fails(
            &["recovery-code", unknown_name],
            &environment,
            "unknown_user",
        )
        .await;
    }
    assert_fails(&["recovery-code"], &environment, "usage").await;
    assert_fails(&["recovery-code", "Ada", "SECRET"], &environment, "usage").await;
    let codes: i64 = test_database
        .fetch_as_admin("SELECT count(*) FROM core.recovery_codes")
        .await;
    assert_eq!(codes, 0);
}

#[tokio::test]
async fn issued_recovery_code_is_logged_without_code_and_name() {
    let test_database = TestDatabase::migrated().await;
    test_database.complete_setup_as_admin().await;
    let (_, printed) = run(
        &["recovery-code", "Ada"],
        &[(MIGRATION_DATABASE_URL, &test_database.admin_url())],
    )
    .await;
    let code = printed.lines().next().unwrap();
    let log = printed.lines().last().unwrap();
    let event: Value = serde_json::from_str(log).unwrap();
    assert_eq!(event["message"], "a Recovery Code was issued");
    for content in [code, &code.replace('-', ""), "Ada"] {
        assert!(!log.contains(content), "{log}");
    }
}

/// In the container of the running Core both commands fail: it knows only the login role.
#[tokio::test]
async fn codes_cannot_be_issued_with_the_login_role_of_the_core() {
    let test_database = TestDatabase::migrated().await;
    test_database.complete_setup_as_admin().await;
    let login_url = test_database.login_url();
    for arguments in [&["setup-code"][..], &["recovery-code", "Ada"]] {
        assert_fails(arguments, &[(DATABASE_URL, &login_url)], "configuration").await;
        assert_fails(arguments, &[(MIGRATION_DATABASE_URL, &login_url)], "query").await;
    }
}

#[tokio::test]
async fn serve_deletes_expired_sessions_and_keeps_valid_ones() {
    let test_database = TestDatabase::migrated().await;
    test_database.complete_setup_as_admin().await;
    test_database
        .execute_as_admin(
            "INSERT INTO core.sessions (user_id, token_hash, device_name, last_used_at, is_persistent)
               SELECT id, sha256(device_name::bytea), device_name, now() - unused_for, is_persistent
                 FROM core.users, (VALUES ('Expired', interval '91 days', true), ('Valid', interval '89 days', true),
                                          ('Expired browser', interval '25 hours', false),
                                          ('Valid browser', interval '23 hours', false))
                                  AS devices (device_name, unused_for, is_persistent)",
        )
        .await;
    let listen_address = free_address().await.to_string();
    let login_url = test_database.login_url();
    let environment = [
        (DATABASE_URL, login_url.as_str()),
        (LISTEN_ADDRESS, &listen_address),
        RELYING_PARTY,
        CERTIFICATES,
    ];
    let _server = core(&["serve"], &environment).spawn().unwrap();
    retry("the expired Session is deleted", async || {
        let devices: Vec<String> = test_database
            .fetch_as_admin("SELECT array_agg(device_name ORDER BY device_name) FROM core.sessions")
            .await;
        (devices == ["Valid", "Valid browser"]).then_some(())
    })
    .await;
}
