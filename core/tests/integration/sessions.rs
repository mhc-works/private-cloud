use axum::http::StatusCode;
use serde_json::{Value, json};

use crate::http::{
    core, error, post, send_to, send_with_authorization, send_with_token, unreachable_database,
};
use crate::sign_in::{SignedInAda, token};

const BOB_ID: &str = "00000000-0000-0000-0000-00000000000b";
pub const BOB_TOKEN: &str = "token-of-bob";

/// The Setup creates only the first User, so Bob comes into being past the Core.
pub async fn add_bob(ada: &SignedInAda) {
    ada.test_database
        .execute_as_admin(&format!(
            "INSERT INTO core.users (id, name, role) VALUES ('{BOB_ID}', 'Bob', 'user');
             INSERT INTO core.sessions (user_id, token_hash, device_name)
               VALUES ('{BOB_ID}', sha256('{BOB_TOKEN}'), 'Phone of Bob');"
        ))
        .await;
}

async fn sessions(ada: &SignedInAda, token: &str) -> Vec<Value> {
    let (status, body) = send_with_token(&ada.core, "GET", "/sessions", token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body.as_array().unwrap().clone()
}

async fn end(ada: &SignedInAda, session: &Value, token: &str) -> (StatusCode, Value) {
    let path = format!("/sessions/{}", session["id"].as_str().unwrap());
    send_with_token(&ada.core, "DELETE", &path, token).await
}

pub async fn me(ada: &SignedInAda, token: &str) -> (StatusCode, Value) {
    send_with_token(&ada.core, "GET", "/me", token).await
}

/// Lets every Session look unused since `interval`.
pub async fn set_last_use(ada: &SignedInAda, interval: &str) {
    ada.test_database
        .execute_as_admin(&format!(
            "UPDATE core.sessions SET last_used_at = now() - interval '{interval}'"
        ))
        .await;
}

async fn is_last_use_older_than(ada: &SignedInAda, interval: &str) -> bool {
    ada.test_database
        .fetch_as_admin(&format!(
            "SELECT last_used_at < now() - interval '{interval}' FROM core.sessions"
        ))
        .await
}

#[tokio::test]
async fn me_names_the_user_of_the_session() {
    let ada = SignedInAda::new(Value::Null).await;
    let id: String = ada
        .test_database
        .fetch_as_admin("SELECT id::text FROM core.users")
        .await;
    assert_eq!(
        me(&ada, &ada.token).await,
        (
            StatusCode::OK,
            json!({"id": id, "name": "Ada", "role": "admin"})
        )
    );
}

#[tokio::test]
async fn requests_without_a_valid_token_are_not_signed_in() {
    let ada = SignedInAda::new(Value::Null).await;
    let token = &ada.token;
    let not_signed_in = error(401, "not_signed_in");
    assert_eq!(send_to(&ada.core, "GET", "/me").await, not_signed_in);
    for authorization in [
        String::new(),
        "Bearer".into(),
        "Bearer ".into(),
        "Bearer unknown".into(),
        token.clone(),
        format!("Basic {token}"),
        format!("Bearer {token}x"),
        format!("Bearer {token} {token}"),
    ] {
        for (method, path) in [("GET", "/me"), ("DELETE", "/sessions/unknown")] {
            assert_eq!(
                send_with_authorization(&ada.core, method, path, &authorization).await,
                not_signed_in,
                "{method} {path}"
            );
        }
    }
    let lower_case = format!("bearer {token}");
    let (status, _) = send_with_authorization(&ada.core, "GET", "/me", &lower_case).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn only_protected_operations_look_up_the_token() {
    let without_database = core(unreachable_database());
    assert_eq!(
        send_with_token(&without_database, "GET", "/me", "token").await,
        error(503, "unavailable")
    );
    for (method, path) in [
        ("GET", "/status"),
        ("GET", "/.well-known/assetlinks.json"),
        ("POST", "/sign-in/begin"),
    ] {
        let (status, _) = send_with_token(&without_database, method, path, "token").await;
        assert_eq!(status, StatusCode::OK, "{path}");
    }
}

#[tokio::test]
async fn list_shows_the_devices_and_another_one_can_be_signed_out() {
    let ada = SignedInAda::new("Phone".into()).await;
    ada.test_database
        .execute_as_admin(
            "UPDATE core.sessions SET created_at = '2026-01-02 03:04:05.678+00',
                    last_used_at = now() - interval '3 hours'",
        )
        .await;
    let tablet = token(&ada.sign_in("Tablet".into()).await.1);

    let list = sessions(&ada, &tablet).await;
    let field = |name: &str| list.iter().map(|entry| entry[name].clone()).collect();
    let device_names: Vec<Value> = field("device_name");
    assert_eq!(device_names, ["Tablet", "Phone"], "last used first");
    let is_current: Vec<Value> = field("is_current");
    assert_eq!(is_current, [true, false]);
    let phone = &list[1];
    assert_eq!(phone["created_at"], "2026-01-02T03:04:05Z");
    let last_used_at = phone["last_used_at"].as_str().unwrap();
    let is_three_hours_ago: bool = ada
        .test_database
        .fetch_as_admin(&format!(
            "SELECT now() - timestamptz '{last_used_at}'
                    BETWEEN interval '3 hours' AND interval '3 hours 1 minute'"
        ))
        .await;
    assert!(is_three_hours_ago, "{last_used_at}");
    assert_eq!(phone.as_object().unwrap().len(), 5, "no token or hash");

    let no_content = (StatusCode::NO_CONTENT, Value::Null);
    assert_eq!(end(&ada, phone, &tablet).await, no_content);
    assert_eq!(me(&ada, &ada.token).await, error(401, "not_signed_in"));
    assert_eq!(sessions(&ada, &tablet).await.len(), 1);

    assert_eq!(
        end(&ada, phone, &tablet).await,
        error(404, "unknown_session")
    );
    for id in ["no-uuid", "%ff", BOB_ID] {
        assert_eq!(
            send_with_token(&ada.core, "DELETE", &format!("/sessions/{id}"), &tablet).await,
            error(404, "unknown_session"),
            "{id}"
        );
    }
}

#[tokio::test]
async fn sign_out_ends_only_the_current_session() {
    let ada = SignedInAda::new(Value::Null).await;
    let tablet = token(&ada.sign_in(Value::Null).await.1);
    assert_eq!(
        send_with_token(&ada.core, "POST", "/sign-out", &tablet).await,
        (StatusCode::NO_CONTENT, Value::Null)
    );
    assert_eq!(me(&ada, &tablet).await, error(401, "not_signed_in"));
    assert_eq!(me(&ada, &ada.token).await.0, StatusCode::OK);
}

#[tokio::test]
async fn users_neither_see_nor_end_sessions_of_each_other() {
    let ada = SignedInAda::new("Phone of Ada".into()).await;
    add_bob(&ada).await;
    let of_ada = sessions(&ada, &ada.token).await;
    let of_bob = sessions(&ada, BOB_TOKEN).await;
    for (list, device_name) in [(&of_ada, "Phone of Ada"), (&of_bob, "Phone of Bob")] {
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["device_name"], device_name);
    }

    let unknown_session = error(404, "unknown_session");
    assert_eq!(end(&ada, &of_bob[0], &ada.token).await, unknown_session);
    assert_eq!(end(&ada, &of_ada[0], BOB_TOKEN).await, unknown_session);
    for (token, name) in [(ada.token.as_str(), "Ada"), (BOB_TOKEN, "Bob")] {
        assert_eq!(me(&ada, token).await.1["name"], name);
    }
}

#[tokio::test]
async fn session_expires_after_90_days_without_use() {
    let ada = SignedInAda::new("Phone".into()).await;
    let tablet = token(&ada.sign_in("Tablet".into()).await.1);
    set_last_use(&ada, "89 days 23 hours").await;
    assert_eq!(me(&ada, &tablet).await.0, StatusCode::OK, "use extends it");
    ada.test_database
        .execute_as_admin(
            "UPDATE core.sessions SET last_used_at = last_used_at - interval '1 hour'",
        )
        .await;

    assert_eq!(me(&ada, &ada.token).await, error(401, "not_signed_in"));
    let list = sessions(&ada, &tablet).await;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["device_name"], "Tablet");
}

#[tokio::test]
async fn session_that_is_not_persistent_expires_after_24_hours_without_use() {
    let ada = SignedInAda::new("Phone".into()).await;
    let mut body = ada.sign_in_body("Browser".into()).await;
    body["is_persistent"] = false.into();
    let (_, answer) = post(&ada.core, "/sign-in/complete", &body).await;
    let browser = token(&answer);

    set_last_use(&ada, "23 hours 59 minutes").await;
    assert_eq!(me(&ada, &browser).await.0, StatusCode::OK);
    set_last_use(&ada, "24 hours").await;
    assert_eq!(me(&ada, &browser).await, error(401, "not_signed_in"));
    let list = sessions(&ada, &ada.token).await;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["device_name"], "Phone");
}

#[tokio::test]
async fn last_use_is_written_at_most_once_a_minute() {
    let ada = SignedInAda::new(Value::Null).await;
    set_last_use(&ada, "50 seconds").await;
    me(&ada, &ada.token).await;
    assert!(is_last_use_older_than(&ada, "50 seconds").await);

    set_last_use(&ada, "61 seconds").await;
    me(&ada, &ada.token).await;
    assert!(!is_last_use_older_than(&ada, "30 seconds").await);
}
