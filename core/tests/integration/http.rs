use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use private_cloud_core::api;
use private_cloud_core::database::Database;
use private_cloud_core::passkey::{CertificateFingerprint, Passkeys};
use private_cloud_core::web_app::WebApp;
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::postgres::TestDatabase;

/// Nothing listens on port 1.
const UNREACHABLE_DATABASE_URL: &str = "postgres://core@127.0.0.1:1/core";

pub const RELYING_PARTY_ID: &str = "core.example.org";
/// The bytes 0 to 31, and the origin that Android derives from them.
pub const ANDROID_FINGERPRINT: &str = "00:01:02:03:04:05:06:07:08:09:0A:0B:0C:0D:0E:0F:10:11:12:13:14:15:16:17:18:19:1A:1B:1C:1D:1E:1F";
pub const WEB_ORIGIN: &str = "https://core.example.org";
/// Web pages that are not the Web App of this Core.
pub const FOREIGN_WEB_ORIGINS: [&str; 7] = [
    "https://evil.example",
    "https://evil.core.example.org",
    "https://example.org",
    "https://core.example.org.evil.example",
    "https://core.example.org:8443",
    "http://core.example.org",
    "http://core.example.org:443",
];
pub const ANDROID_ORIGIN: &str = "android:apk-key-hash:AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8"; // gitleaks:allow

pub fn core(database: Database) -> Router {
    core_with(database, vec![ANDROID_FINGERPRINT.parse().unwrap()], None)
}

pub fn core_without_certificate(database: Database) -> Router {
    core_with(database, Vec::new(), None)
}

pub fn core_with_web_app(web_app: WebApp) -> Router {
    core_with(unreachable_database(), Vec::new(), Some(web_app))
}

fn core_with(
    database: Database,
    certificates: Vec<CertificateFingerprint>,
    web_app: Option<WebApp>,
) -> Router {
    let passkeys = Passkeys::new(&RELYING_PARTY_ID.parse().unwrap(), certificates).unwrap();
    api::router(database, passkeys, web_app)
}

pub async fn send(database: Database, method: &str, path: &str) -> (StatusCode, Value) {
    send_to(&core(database), method, path).await
}

pub async fn send_to(core: &Router, method: &str, path: &str) -> (StatusCode, Value) {
    let request = Request::builder().method(method).uri(path);
    answer(core, request.body(Body::empty()).unwrap()).await
}

pub async fn post(core: &Router, path: &str, body: &Value) -> (StatusCode, Value) {
    let request = Request::post(path).header(header::CONTENT_TYPE, "application/json");
    answer(core, request.body(Body::from(body.to_string())).unwrap()).await
}

pub async fn send_json_with_token(
    core: &Router,
    method: &str,
    path: &str,
    token: &str,
    body: &Value,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    answer(core, request.body(Body::from(body.to_string())).unwrap()).await
}

/// Request without a body, as a signed-in device sends it.
pub async fn send_with_token(
    core: &Router,
    method: &str,
    path: &str,
    token: &str,
) -> (StatusCode, Value) {
    send_with_authorization(core, method, path, &format!("Bearer {token}")).await
}

pub async fn send_with_authorization(
    core: &Router,
    method: &str,
    path: &str,
    authorization: &str,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header(header::AUTHORIZATION, authorization);
    answer(core, request.body(Body::empty()).unwrap()).await
}

pub fn error(status: u16, code: &str) -> (StatusCode, Value) {
    (
        StatusCode::from_u16(status).unwrap(),
        json!({ "error": code }),
    )
}

/// The body of an answer without content is `null`.
async fn answer(core: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = core.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    if body.is_empty() {
        return (status, Value::Null);
    }
    (status, serde_json::from_slice(&body).unwrap())
}

pub fn unreachable_database() -> Database {
    Database::new(UNREACHABLE_DATABASE_URL.parse().unwrap())
}

async fn assert_status(database: Database, status: &str, reachable: &str, setup: &str) {
    assert_eq!(
        send(database, "GET", "/status").await,
        (
            StatusCode::OK,
            json!({"status": status, "database": reachable, "setup": setup})
        )
    );
}

#[tokio::test]
async fn status_reports_open_setup_without_users() {
    let test_database = TestDatabase::migrated().await;
    assert_status(test_database.database(), "ok", "reachable", "open").await;
}

#[tokio::test]
async fn status_reports_completed_setup() {
    let test_database = TestDatabase::migrated().await;
    test_database.complete_setup_as_admin().await;
    assert_status(test_database.database(), "ok", "reachable", "completed").await;
}

#[tokio::test]
async fn status_answers_without_postgres() {
    assert_status(unreachable_database(), "degraded", "unreachable", "unknown").await;
}

#[tokio::test]
async fn status_reports_a_database_without_schema() {
    let test_database = TestDatabase::empty().await;
    assert_status(test_database.database(), "degraded", "reachable", "unknown").await;
}

#[tokio::test]
async fn unknown_paths_and_methods_answer_with_a_code() {
    for (method, path) in [
        ("GET", "/unknown"),
        ("GET", "/status/"),
        ("GET", "/%ff"),
        ("POST", "/status"),
        ("PROPFIND", "/status"),
    ] {
        assert_eq!(
            send(unreachable_database(), method, path).await,
            (StatusCode::NOT_FOUND, json!({"error": "unknown_operation"})),
            "{method} {path}"
        );
    }
}
