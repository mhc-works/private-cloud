use std::time::Duration;

use axum::Router;
use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::postgres::PgConnectOptions;
use sqlx::{ConnectOptions, Connection};

use crate::authenticator::SoftwareAuthenticator;
use crate::command_line::issue_recovery_code;
use crate::http::{WEB_ORIGIN, core, error, post, unreachable_database};
use crate::logs::LogBuffer;
use crate::sessions::{BOB_TOKEN, add_bob, me, set_last_use};
use crate::setup::{CEREMONY_VALIDITY, advance_clock};
use crate::sign_in::{SignedInAda, current_device_name, token};

/// Any number: the test holds this advisory lock.
const SESSION_CREATION_LOCK: i64 = 1;
const LOCK_POLL_INTERVAL: Duration = Duration::from_millis(20);
const LOCK_TIMEOUT: Duration = Duration::from_secs(10);

async fn begin(core: &Router, code: &str) -> (StatusCode, Value) {
    post(core, "/recovery/begin", &json!({ "code": code })).await
}

async fn complete(core: &Router, body: &Value) -> (StatusCode, Value) {
    post(core, "/recovery/complete", body).await
}

/// Begins a recovery and returns the new passkey with the body for `/recovery/complete`.
async fn begun_recovery(ada: &SignedInAda, code: &str) -> (SoftwareAuthenticator, Value) {
    let (status, body) = begin(&ada.core, code).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let mut authenticator = SoftwareAuthenticator::new();
    let answer = authenticator.register(body["options"].as_str().unwrap());
    let body = json!({"ceremony": body["ceremony"], "answer": answer, "device_name": "New phone"});
    (authenticator, body)
}

/// Everything that a recovery can change.
async fn stored_access(ada: &SignedInAda) -> String {
    ada.test_database
        .fetch_as_admin(
            "SELECT concat((SELECT json_agg(passkeys ORDER BY credential_id) FROM core.passkeys),
                           (SELECT json_agg(sessions ORDER BY id) FROM core.sessions),
                           (SELECT json_agg(recovery_codes ORDER BY user_id) FROM core.recovery_codes))",
        )
        .await
}

/// Sends the requests in this order. Every request stops where it creates its Session, or waits for another one that
/// stopped there. Then all continue.
async fn complete_at_the_same_time(
    ada: &SignedInAda,
    requests: [(&'static str, Value); 2],
) -> [(StatusCode, Value); 2] {
    ada.test_database
        .execute_as_admin(&format!(
            "CREATE FUNCTION wait() RETURNS trigger LANGUAGE plpgsql AS $$
               BEGIN PERFORM pg_advisory_xact_lock({SESSION_CREATION_LOCK}); RETURN NEW; END $$;
             CREATE TRIGGER wait BEFORE INSERT ON core.sessions FOR EACH ROW EXECUTE FUNCTION wait();"
        ))
        .await;
    let options: PgConnectOptions = ada.test_database.admin_url().parse().unwrap();
    let mut admin = options.connect().await.unwrap();
    let mut lock = admin.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(SESSION_CREATION_LOCK)
        .execute(&mut *lock)
        .await
        .unwrap();

    let mut waiting_requests: i64 = 0;
    let running = requests.map(|(path, body)| {
        let core = ada.core.clone();
        async move { post(&core, path, &body).await }
    });
    let mut started = Vec::new();
    for request in running {
        started.push(tokio::spawn(request));
        waiting_requests += 1;
        tokio::time::timeout(LOCK_TIMEOUT, async {
            while ada
                .test_database
                .fetch_as_admin::<i64>(
                    "SELECT count(*) FROM pg_stat_activity
                      WHERE datname = current_database() AND wait_event_type = 'Lock'",
                )
                .await
                < waiting_requests
            {
                tokio::time::sleep(LOCK_POLL_INTERVAL).await;
            }
        })
        .await
        .expect("the request waits for a lock");
    }
    lock.commit().await.unwrap();
    let second = started.pop().unwrap();
    let first = started.pop().unwrap();
    [first.await.unwrap(), second.await.unwrap()]
}

#[tokio::test]
async fn recovery_replaces_all_passkeys_and_sessions_of_the_user() {
    let mut ada = SignedInAda::new("Phone".into()).await;
    let tablet = token(&ada.sign_in("Tablet".into()).await.1);
    ada.test_database
        .execute_as_admin(
            "INSERT INTO core.passkeys (credential_id, user_id, credential)
               SELECT 'second', user_id, credential FROM core.passkeys;
             UPDATE core.sessions SET last_used_at = now() - interval '91 days' WHERE device_name = 'Tablet';",
        )
        .await;
    let code = issue_recovery_code(&ada.test_database, "Ada").await;
    let before = me(&ada, &ada.token).await;
    let (authenticator, body) = begun_recovery(&ada, &code).await;
    assert_eq!(
        me(&ada, &ada.token).await,
        before,
        "nothing has changed yet"
    );
    let (status, body) = complete(&ada.core, &body).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let new_token = token(&body);
    assert_eq!(me(&ada, &new_token).await, before, "the same User");
    assert_eq!(
        current_device_name(&ada.core, &new_token).await,
        "New phone"
    );
    for old_token in [&ada.token, &tablet] {
        assert_eq!(me(&ada, old_token).await, error(401, "not_signed_in"));
    }
    let rows: Vec<i64> = ada
        .test_database
        .fetch_as_admin(
            "SELECT ARRAY[(SELECT count(*) FROM core.passkeys), (SELECT count(*) FROM core.sessions),
                          (SELECT count(*) FROM core.recovery_codes)]",
        )
        .await;
    assert_eq!(rows, [1, 1, 0], "the expired Session is deleted as well");

    let rejected = error(401, "sign_in_rejected");
    assert_eq!(ada.sign_in(Value::Null).await, rejected, "old passkey");
    ada.authenticator = authenticator;
    let (status, body) = ada.sign_in(Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn options_name_the_same_user_and_the_code_stays_valid_until_the_end() {
    let ada = SignedInAda::new(Value::Null).await;
    let code = issue_recovery_code(&ada.test_database, "Ada").await;
    let before = stored_access(&ada).await;
    for _ in 0..2 {
        let (_, body) = begin(&ada.core, &code.to_lowercase()).await;
        let options: Value = serde_json::from_str(body["options"].as_str().unwrap()).unwrap();
        assert_eq!(options["user"]["id"], ada.authenticator.user_handle);
        assert_eq!(options["user"]["name"], "Ada");
    }
    assert_eq!(stored_access(&ada).await, before);
}

#[tokio::test]
async fn invalid_code_is_rejected_at_the_beginning() {
    let ada = SignedInAda::new(Value::Null).await;
    let invalid_code = error(403, "invalid_code");
    assert_eq!(begin(&ada.core, "").await, invalid_code, "no code exists");

    let replaced = issue_recovery_code(&ada.test_database, "Ada").await;
    let code = issue_recovery_code(&ada.test_database, "Ada").await;
    for wrong in [&replaced, "0000-0000-0000", "ÄÖÜ", "Ada"] {
        assert_eq!(begin(&ada.core, wrong).await, invalid_code, "{wrong}");
    }
    ada.test_database
        .execute_as_admin("UPDATE core.recovery_codes SET expires_at = now()")
        .await;
    assert_eq!(begin(&ada.core, &code).await, invalid_code, "expired");

    let code = issue_recovery_code(&ada.test_database, "Ada").await;
    let (_, body) = begun_recovery(&ada, &code).await;
    assert_eq!(complete(&ada.core, &body).await.0, StatusCode::OK);
    assert_eq!(begin(&ada.core, &code).await, invalid_code, "used");
}

#[tokio::test]
async fn code_must_still_be_valid_at_the_end() {
    let ada = SignedInAda::new(Value::Null).await;
    for (reason, invalidate) in [
        (
            "expired",
            "UPDATE core.recovery_codes SET expires_at = now()",
        ),
        ("replaced", "UPDATE core.recovery_codes SET code_hash = ''"),
        ("used", "DELETE FROM core.recovery_codes"),
    ] {
        let code = issue_recovery_code(&ada.test_database, "Ada").await;
        let (_, body) = begun_recovery(&ada, &code).await;
        ada.test_database.execute_as_admin(invalidate).await;
        let before = stored_access(&ada).await;
        assert_eq!(
            complete(&ada.core, &body).await,
            error(403, "invalid_code"),
            "{reason}"
        );
        assert_eq!(stored_access(&ada).await, before, "{reason}");
    }
}

#[tokio::test]
async fn failure_in_any_step_changes_nothing() {
    let ada = SignedInAda::new(Value::Null).await;
    let code = issue_recovery_code(&ada.test_database, "Ada").await;
    let before = stored_access(&ada).await;

    let (_, mut body) = begun_recovery(&ada, &code).await;
    body["answer"] = "{".into();
    assert_eq!(
        complete(&ada.core, &body).await,
        error(400, "passkey_rejected")
    );
    assert_eq!(stored_access(&ada).await, before);

    ada.test_database
        .execute_as_admin(
            "CREATE FUNCTION fail() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE 'failure'; END $$;",
        )
        .await;
    for step in [
        "DELETE ON core.recovery_codes",
        "DELETE ON core.passkeys",
        "DELETE ON core.sessions",
        "INSERT ON core.passkeys",
        "INSERT ON core.sessions",
    ] {
        let table = step.rsplit(' ').next().unwrap();
        ada.test_database
            .execute_as_admin(&format!(
                "CREATE TRIGGER failure AFTER {step} FOR EACH ROW EXECUTE FUNCTION fail()"
            ))
            .await;
        let (_, body) = begun_recovery(&ada, &code).await;
        assert_eq!(
            complete(&ada.core, &body).await,
            error(503, "unavailable"),
            "{step}"
        );
        assert_eq!(stored_access(&ada).await, before, "{step}");
        ada.test_database
            .execute_as_admin(&format!("DROP TRIGGER failure ON {table}"))
            .await;
    }
    let (_, body) = begun_recovery(&ada, &code).await;
    assert_eq!(complete(&ada.core, &body).await.0, StatusCode::OK);
}

#[tokio::test]
async fn other_users_keep_their_access() {
    let ada = SignedInAda::new(Value::Null).await;
    add_bob(&ada).await;
    ada.test_database
        .execute_as_admin(
            "INSERT INTO core.passkeys (credential_id, user_id, credential)
               SELECT 'passkey of Bob', id, '{}' FROM core.users WHERE name = 'Bob'",
        )
        .await;
    let code_of_bob = issue_recovery_code(&ada.test_database, "Bob").await;
    let code_of_ada = issue_recovery_code(&ada.test_database, "Ada").await;
    let (_, body) = begun_recovery(&ada, &code_of_ada).await;
    assert_eq!(complete(&ada.core, &body).await.0, StatusCode::OK);

    assert_eq!(me(&ada, BOB_TOKEN).await.1["name"], "Bob");
    let keeps_passkey: bool = ada
        .test_database
        .fetch_as_admin(
            "SELECT EXISTS (SELECT FROM core.passkeys WHERE credential_id = 'passkey of Bob')",
        )
        .await;
    assert!(keeps_passkey);
    let (_, body) = begun_recovery(&ada, &code_of_bob).await;
    let (_, body) = complete(&ada.core, &body).await;
    assert_eq!(me(&ada, &token(&body)).await.1["name"], "Bob");
}

#[tokio::test]
async fn session_of_a_simultaneous_sign_in_ends_with_the_recovery() {
    let ada = SignedInAda::new(Value::Null).await;
    let code = issue_recovery_code(&ada.test_database, "Ada").await;
    let sign_in = ada.sign_in_body(Value::Null).await;
    let (_, recovery) = begun_recovery(&ada, &code).await;
    let [sign_in, recovery] = complete_at_the_same_time(
        &ada,
        [
            ("/sign-in/complete", sign_in),
            ("/recovery/complete", recovery),
        ],
    )
    .await;
    assert_eq!(sign_in.0, StatusCode::OK, "it was first");
    assert_eq!(
        me(&ada, &token(&sign_in.1)).await,
        error(401, "not_signed_in")
    );
    assert_eq!(me(&ada, &token(&recovery.1)).await.0, StatusCode::OK);
}

#[tokio::test]
async fn sign_in_during_a_recovery_is_rejected() {
    let ada = SignedInAda::new(Value::Null).await;
    let code = issue_recovery_code(&ada.test_database, "Ada").await;
    let sign_in = ada.sign_in_body(Value::Null).await;
    let (_, recovery) = begun_recovery(&ada, &code).await;
    let [recovery, sign_in] = complete_at_the_same_time(
        &ada,
        [
            ("/recovery/complete", recovery),
            ("/sign-in/complete", sign_in),
        ],
    )
    .await;
    assert_eq!(sign_in, error(401, "sign_in_rejected"));
    assert_eq!(me(&ada, &token(&recovery.1)).await.0, StatusCode::OK);
}

#[tokio::test]
async fn simultaneous_recoveries_use_the_code_only_once() {
    let ada = SignedInAda::new(Value::Null).await;
    let code = issue_recovery_code(&ada.test_database, "Ada").await;
    let (_, first) = begun_recovery(&ada, &code).await;
    let (_, second) = begun_recovery(&ada, &code).await;
    let [first, second] = complete_at_the_same_time(
        &ada,
        [
            ("/recovery/complete", first),
            ("/recovery/complete", second),
        ],
    )
    .await;
    assert_eq!(second, error(403, "invalid_code"));
    assert_eq!(me(&ada, &token(&first.1)).await.0, StatusCode::OK);
}

#[tokio::test]
async fn ceremony_works_once_and_for_five_minutes() {
    let ada = SignedInAda::new(Value::Null).await;
    let code = issue_recovery_code(&ada.test_database, "Ada").await;
    let unknown_ceremony = error(400, "unknown_ceremony");
    let sign_in = ada.sign_in_body(Value::Null).await;
    assert_eq!(complete(&ada.core, &sign_in).await, unknown_ceremony);

    let (_, expired) = begun_recovery(&ada, &code).await;
    advance_clock(CEREMONY_VALIDITY).await;
    assert_eq!(complete(&ada.core, &expired).await, unknown_ceremony);

    let (_, body) = begun_recovery(&ada, &code).await;
    assert_eq!(complete(&ada.core, &body).await.0, StatusCode::OK);
    assert_eq!(complete(&ada.core, &body).await, unknown_ceremony);
}

#[tokio::test]
async fn recovery_is_unavailable_without_database() {
    let without_database = core(unreachable_database());
    assert_eq!(
        begin(&without_database, "AAAA-AAAA-AAAA").await,
        error(503, "unavailable")
    );
}

#[tokio::test]
async fn new_passkey_of_the_web_app_gets_a_short_session_and_signs_in_the_android_app() {
    let mut ada = SignedInAda::new(Value::Null).await;
    let code = issue_recovery_code(&ada.test_database, "Ada").await;
    let (_, begun) = begin(&ada.core, &code).await;
    let mut authenticator = SoftwareAuthenticator::new();
    authenticator.origin = WEB_ORIGIN.into();
    let answer = authenticator.register(begun["options"].as_str().unwrap());
    let body = json!({"ceremony": begun["ceremony"], "answer": answer, "is_persistent": false});
    let (status, body) = complete(&ada.core, &body).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    set_last_use(&ada, "24 hours").await;
    assert_eq!(me(&ada, &token(&body)).await, error(401, "not_signed_in"));

    authenticator.origin = ada.authenticator.origin.clone();
    ada.authenticator = authenticator;
    let (status, body) = ada.sign_in("Phone".into()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn log_records_rejection_and_replacement_without_content() {
    let ada = SignedInAda::new(Value::Null).await;
    let code = issue_recovery_code(&ada.test_database, "Ada").await;
    let log = LogBuffer::default();
    let guard = log.capture();
    begin(&ada.core, "SECRET-CODE").await;
    let (_, late) = begun_recovery(&ada, &code).await;
    let (_, body) = begun_recovery(&ada, &code).await;
    let (_, answer) = complete(&ada.core, &body).await;
    complete(&ada.core, &late).await;
    drop(guard);

    let text = log.text();
    let messages: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["message"].clone())
        .collect();
    let (rejected, replaced) = (
        "a Recovery Code was rejected",
        "a passkey was replaced with a Recovery Code",
    );
    assert_eq!(
        messages,
        [
            rejected, "request", "request", "request", replaced, "request", rejected, "request"
        ]
    );
    let user_id: String = ada
        .test_database
        .fetch_as_admin("SELECT id::text FROM core.users")
        .await;
    for content in [
        "SECRET",
        "Ada",
        "New phone",
        &code,
        &code.replace('-', ""),
        &user_id,
        ada.authenticator.user_handle.as_str().unwrap(),
        body["ceremony"].as_str().unwrap(),
        &token(&answer),
    ] {
        assert!(!text.contains(content), "{content}: {text}");
    }
}
