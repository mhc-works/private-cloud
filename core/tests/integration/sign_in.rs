use axum::Router;
use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::authenticator::SoftwareAuthenticator;
use crate::http::{
    FOREIGN_WEB_ORIGINS, RELYING_PARTY_ID, WEB_ORIGIN, core, core_without_certificate, error, post,
    send_to, send_with_token, unreachable_database,
};
use crate::logs::LogBuffer;
use crate::postgres::TestDatabase;
use crate::setup::{CEREMONY_VALIDITY, Fixture, advance_clock};

/// Ada after the Setup, with the passkey and the Session of the first device.
pub struct SignedInAda {
    pub test_database: TestDatabase,
    pub core: Router,
    pub token: String,
    pub authenticator: SoftwareAuthenticator,
}

impl SignedInAda {
    pub async fn new(device_name: Value) -> Self {
        let fixture = Fixture::new().await;
        let begun = fixture.begin("Ada").await;
        let mut authenticator = SoftwareAuthenticator::new();
        let answer = authenticator.register(&begun.options);
        let body =
            json!({"ceremony": begun.ceremony, "answer": answer, "device_name": device_name});
        let (status, body) = post(&fixture.core, "/setup/complete", &body).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        Self {
            test_database: fixture.test_database,
            core: fixture.core,
            token: token(&body),
            authenticator,
        }
    }

    /// The body for `/sign-in/complete`.
    pub async fn sign_in_body(&self, device_name: Value) -> Value {
        let (ceremony, options) = begin(&self.core).await;
        let answer = self.authenticator.sign_in(&options);
        json!({"ceremony": ceremony, "answer": answer, "device_name": device_name})
    }

    pub async fn sign_in(&self, device_name: Value) -> (StatusCode, Value) {
        let body = self.sign_in_body(device_name).await;
        complete(&self.core, &body).await
    }

    async fn session_count(&self) -> i64 {
        self.test_database
            .fetch_as_admin("SELECT count(*) FROM core.sessions")
            .await
    }

    async fn stored_counter(&self) -> i32 {
        self.test_database
            .fetch_as_admin("SELECT (credential->>'counter')::int FROM core.passkeys")
            .await
    }
}

/// Every completed ceremony answers with the token and nothing else, so it cannot show a code either.
pub fn token(body: &Value) -> String {
    assert_eq!(body.as_object().unwrap().len(), 1, "{body}");
    body["token"].as_str().unwrap().to_owned()
}

async fn begin(core: &Router) -> (String, String) {
    let (status, body) = send_to(core, "POST", "/sign-in/begin").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let text = |field: &str| body[field].as_str().unwrap().to_owned();
    (text("ceremony"), text("options"))
}

async fn complete(core: &Router, body: &Value) -> (StatusCode, Value) {
    post(core, "/sign-in/complete", body).await
}

#[tokio::test]
async fn options_name_neither_a_user_nor_passkeys() {
    // Works without a database: the options cannot depend on a User.
    let (_, options) = begin(&core(unreachable_database())).await;
    let options: Value = serde_json::from_str(&options).unwrap();
    assert_eq!(options["rpId"], RELYING_PARTY_ID);
    assert_eq!(options["userVerification"], "required");
    assert_eq!(
        options["allowCredentials"].as_array().map_or(0, Vec::len),
        0
    );
}

#[tokio::test]
async fn existing_passkey_signs_in_another_device() {
    let ada = SignedInAda::new(Value::Null).await;
    let (status, body) = ada.sign_in("Tablet".into()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let new_token = token(&body);
    assert_eq!(body, json!({ "token": new_token }));
    assert_ne!(new_token, ada.token);
    for token in [&new_token, &ada.token] {
        let (status, _) = send_with_token(&ada.core, "GET", "/me", token).await;
        assert_eq!(status, StatusCode::OK);
    }

    let stores_only_the_hash: bool = ada
        .test_database
        .fetch_as_admin(&format!(
            "SELECT count(*) FILTER (WHERE token_hash = sha256('{new_token}')) = 1
                    AND NOT bool_or(sessions::text LIKE '%{new_token}%') FROM core.sessions"
        ))
        .await;
    assert!(stores_only_the_hash);
}

#[tokio::test]
async fn passkey_of_the_android_app_signs_in_the_web_app() {
    let mut ada = SignedInAda::new(Value::Null).await;
    ada.authenticator.origin = WEB_ORIGIN.into();
    let (status, body) = ada.sign_in("Firefox (Linux)".into()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn web_app_signs_in_without_a_certificate_of_the_android_app() {
    let mut ada = SignedInAda::new(Value::Null).await;
    ada.core = core_without_certificate(ada.test_database.database());
    assert_eq!(
        ada.sign_in(Value::Null).await,
        error(401, "sign_in_rejected"),
        "the Android App"
    );
    ada.authenticator.origin = WEB_ORIGIN.into();
    assert_eq!(ada.sign_in(Value::Null).await.0, StatusCode::OK);
}

#[tokio::test]
async fn new_counter_is_stored_and_must_grow() {
    let mut ada = SignedInAda::new(Value::Null).await;
    ada.authenticator.sign_count = 5;
    assert_eq!(ada.sign_in(Value::Null).await.0, StatusCode::OK);
    assert_eq!(ada.stored_counter().await, 5);

    for sign_count in [5, 4, 0] {
        ada.authenticator.sign_count = sign_count;
        assert_eq!(
            ada.sign_in(Value::Null).await,
            error(401, "sign_in_rejected"),
            "{sign_count}"
        );
    }
    assert_eq!(ada.stored_counter().await, 5);
    assert_eq!(ada.session_count().await, 2);

    ada.authenticator.sign_count = 6;
    assert_eq!(ada.sign_in(Value::Null).await.0, StatusCode::OK);
    assert_eq!(ada.stored_counter().await, 6);
}

#[tokio::test]
async fn rejected_passkeys_create_no_session_and_give_no_reason() {
    type Change = fn(&mut SoftwareAuthenticator);
    let changes: [(&str, Change); 7] = [
        ("unknown User", |authenticator| {
            authenticator.user_handle = "A".repeat(22).into();
        }),
        ("User handle is no ID", |authenticator| {
            authenticator.user_handle = "QWRh".into();
        }),
        ("no User handle", |authenticator| {
            authenticator.user_handle = Value::Null;
        }),
        ("unknown passkey", |authenticator| {
            authenticator.credential_id = rand::random();
        }),
        ("foreign key with the ID of the passkey", |authenticator| {
            let mut foreign = SoftwareAuthenticator::new();
            foreign.credential_id = authenticator.credential_id;
            foreign.user_handle = authenticator.user_handle.clone();
            *authenticator = foreign;
        }),
        ("foreign app", |authenticator| {
            authenticator.origin = format!("android:apk-key-hash:{}", "A".repeat(43));
        }),
        ("no user verification", |authenticator| {
            authenticator.verifies_user = false;
        }),
    ];
    let rejected = error(401, "sign_in_rejected");
    for (reason, change) in changes {
        let mut ada = SignedInAda::new(Value::Null).await;
        change(&mut ada.authenticator);
        assert_eq!(ada.sign_in(Value::Null).await, rejected, "{reason}");
        assert_eq!(ada.session_count().await, 1, "{reason}");
    }

    let mut ada = SignedInAda::new(Value::Null).await;
    for origin in FOREIGN_WEB_ORIGINS {
        ada.authenticator.origin = origin.into();
        assert_eq!(ada.sign_in(Value::Null).await, rejected, "{origin}");
    }

    let ada = SignedInAda::new(Value::Null).await;
    let (_, other_options) = begin(&ada.core).await;
    for (reason, answer) in [
        (
            "answer to another challenge",
            ada.authenticator.sign_in(&other_options),
        ),
        ("broken answer", "{".into()),
    ] {
        let (ceremony, _) = begin(&ada.core).await;
        let body = json!({"ceremony": ceremony, "answer": answer});
        assert_eq!(complete(&ada.core, &body).await, rejected, "{reason}");
    }
    assert_eq!(ada.session_count().await, 1);
}

#[tokio::test]
async fn passkey_of_another_user_is_rejected() {
    let mut ada = SignedInAda::new(Value::Null).await;
    // Bob exists; his ID in Base64 is "AAAAAAAAAAAAAAAAAAAACw".
    ada.test_database
        .execute_as_admin(
            "INSERT INTO core.users (id, name, role)
             VALUES ('00000000-0000-0000-0000-00000000000b', 'Bob', 'user')",
        )
        .await;
    ada.authenticator.user_handle = "AAAAAAAAAAAAAAAAAAAACw".into();
    assert_eq!(
        ada.sign_in(Value::Null).await,
        error(401, "sign_in_rejected")
    );
    assert_eq!(ada.session_count().await, 1);
}

#[tokio::test]
async fn ceremony_works_once_and_for_five_minutes() {
    let ada = SignedInAda::new(Value::Null).await;
    let unknown_ceremony = error(400, "unknown_ceremony");
    let body = ada.sign_in_body(Value::Null).await;
    assert_eq!(complete(&ada.core, &body).await.0, StatusCode::OK);
    assert_eq!(complete(&ada.core, &body).await, unknown_ceremony);

    let expired = ada.sign_in_body(Value::Null).await;
    advance_clock(CEREMONY_VALIDITY).await;
    assert_eq!(complete(&ada.core, &expired).await, unknown_ceremony);
    assert_eq!(ada.session_count().await, 2);
}

pub async fn current_device_name(core: &Router, token: &str) -> Value {
    let (_, sessions) = send_with_token(core, "GET", "/sessions", token).await;
    let mut sessions = sessions.as_array().unwrap().iter();
    let current = sessions.find(|session| session["is_current"] == true);
    current.unwrap()["device_name"].clone()
}

#[tokio::test]
async fn device_names_are_optional_cleaned_and_limited() {
    let ada = SignedInAda::new("\u{7} Pixel\n 9 \0".into()).await;
    let longest = "ä".repeat(64);
    for (typed, stored) in [
        (Value::Null, Value::Null),
        ("".into(), Value::Null),
        (" \t\n".into(), Value::Null),
        (format!(" {longest}\n").into(), longest.into()),
    ] {
        let (status, body) = ada.sign_in(typed).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        let token = token(&body);
        assert_eq!(current_device_name(&ada.core, &token).await, stored);
    }
    let from_setup = current_device_name(&ada.core, &ada.token).await;
    assert_eq!(from_setup, "Pixel 9");

    let mut body = ada.sign_in_body("ä".repeat(65).into()).await;
    let invalid_input = error(400, "invalid_input");
    assert_eq!(complete(&ada.core, &body).await, invalid_input);
    assert_eq!(
        post(&ada.core, "/setup/complete", &body).await,
        invalid_input
    );
    body.as_object_mut().unwrap().remove("device_name");
    assert_eq!(complete(&ada.core, &body).await.0, StatusCode::OK);
}

#[tokio::test]
async fn sign_in_is_unavailable_without_database() {
    let without_database = core(unreachable_database());
    let ada = SignedInAda::new(Value::Null).await;
    let (ceremony, options) = begin(&without_database).await;
    let body = json!({"ceremony": ceremony, "answer": ada.authenticator.sign_in(&options)});
    assert_eq!(
        complete(&without_database, &body).await,
        error(503, "unavailable")
    );
}

#[tokio::test]
async fn log_contains_neither_tokens_nor_ids_nor_device_names() {
    let ada = SignedInAda::new("SecretPhone".into()).await;
    let log = LogBuffer::default();
    let guard = log.capture();
    let body = ada.sign_in_body("SecretTablet".into()).await;
    let new_token = token(&complete(&ada.core, &body).await.1);
    complete(&ada.core, &body).await;
    let (_, user) = send_with_token(&ada.core, "GET", "/me", &new_token).await;
    let (_, sessions) = send_with_token(&ada.core, "GET", "/sessions", &new_token).await;
    let other_id = sessions[1]["id"].as_str().unwrap();
    let path = format!("/sessions/{other_id}");
    send_with_token(&ada.core, "DELETE", &path, &new_token).await;
    send_with_token(&ada.core, "POST", "/sign-out", &new_token).await;
    send_with_token(&ada.core, "GET", "/me", "SECRET-TOKEN").await;
    drop(guard);

    let text = log.text();
    assert_eq!(text.lines().count(), 8, "{text}");
    assert!(text.contains(r#""route":"/sessions/{id}""#), "{text}");
    for content in [
        "Secret",
        "SECRET",
        "Ada",
        body["ceremony"].as_str().unwrap(),
        &ada.token,
        &new_token,
        other_id,
        user["id"].as_str().unwrap(),
    ] {
        assert!(!text.contains(content), "{content}: {text}");
    }
}
