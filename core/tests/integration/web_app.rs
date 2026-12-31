use std::path::PathBuf;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode};
use private_cloud_core::web_app::WebApp;
use tower::ServiceExt;

use crate::http::{core_with_web_app, error, send_to};
use crate::logs::LogBuffer;
use crate::postgres::next_number;

const START_PAGE: &str = "<!doctype html><title>Start</title>";
const UNHASHED_FILES: [&str; 5] = [
    "favicon.svg",
    "icon.png",
    "manifest.webmanifest",
    "ngsw.json",
    "ngsw-worker.js",
];
const HASHED_FILES: [&str; 2] = ["main-ABCD2345.js", "media/cloud-ABCD2345.svg"];

/// A built Web App in a folder of its own, beside a file that nobody may read.
struct BuiltWebApp(PathBuf);

impl BuiltWebApp {
    fn new() -> Self {
        let name = format!(
            "private-cloud-web-test-{}-{}",
            std::process::id(),
            next_number()
        );
        let parent = std::env::temp_dir().join(name);
        let folder = parent.join("web");
        std::fs::create_dir_all(folder.join("media")).unwrap();
        std::fs::write(parent.join("secret"), "SECRET").unwrap();
        std::fs::write(folder.join("index.html"), START_PAGE).unwrap();
        for file in HASHED_FILES.iter().chain(&UNHASHED_FILES) {
            std::fs::write(folder.join(file), file).unwrap();
        }
        Self(parent)
    }

    fn core(&self) -> Router {
        core_with_web_app(WebApp::load(&self.0.join("web")).unwrap())
    }
}

impl Drop for BuiltWebApp {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

async fn request(core: &Router, method: &str, path: &str) -> (StatusCode, HeaderMap, String) {
    let request = Request::builder().method(method).uri(path);
    let response = core
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let (parts, body) = response.into_parts();
    let body = to_bytes(body, usize::MAX).await.unwrap();
    (
        parts.status,
        parts.headers,
        String::from_utf8(body.to_vec()).unwrap(),
    )
}

#[tokio::test]
async fn every_address_of_a_page_gets_the_start_page() {
    let web_app = BuiltWebApp::new();
    for path in [
        "/app/",
        "/app/index.html",
        "/app/today",
        "/app/checklists/00000000-0000-0000-0000-00000000000a",
        "/app/today?query=x",
    ] {
        let (status, headers, body) = request(&web_app.core(), "GET", path).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, START_PAGE));
        assert_eq!(headers["content-type"], "text/html; charset=utf-8");
        assert_eq!(headers["cache-control"], "no-store");
        let policy = headers["content-security-policy"].to_str().unwrap();
        for directive in [
            "default-src 'none';",
            "script-src 'self';",
            "connect-src 'self';",
            "worker-src 'self';",
            "manifest-src 'self';",
            "frame-ancestors 'none';",
            "require-trusted-types-for 'script';",
        ] {
            assert!(policy.contains(directive), "{policy}");
        }
        assert_eq!(headers["x-content-type-options"], "nosniff");
    }
}

#[tokio::test]
async fn domain_leads_to_the_web_app() {
    let web_app = BuiltWebApp::new();
    for path in ["/", "/app"] {
        let (status, headers, _) = request(&web_app.core(), "GET", path).await;
        assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(headers["location"], "/app/");
    }
}

#[tokio::test]
async fn only_files_with_a_hash_are_kept_by_the_browser() {
    let web_app = BuiltWebApp::new();
    let immutable = "public, max-age=31536000, immutable";
    for (file, content_type, cache_control) in [
        (HASHED_FILES[0], "text/javascript; charset=utf-8", immutable),
        (HASHED_FILES[1], "image/svg+xml", immutable),
        ("favicon.svg", "image/svg+xml", "no-cache"),
        ("icon.png", "image/png", "no-cache"),
        (
            "manifest.webmanifest",
            "application/manifest+json",
            "no-cache",
        ),
        // The browser must notice a new version.
        ("ngsw.json", "application/json", "no-cache"),
        (
            "ngsw-worker.js",
            "text/javascript; charset=utf-8",
            "no-cache",
        ),
    ] {
        let path = format!("/app/{file}");
        let (status, headers, body) = request(&web_app.core(), "GET", &path).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, file));
        assert_eq!(headers["content-type"], content_type);
        assert_eq!(headers["cache-control"], cache_control);
        assert_eq!(headers["x-content-type-options"], "nosniff");
        let (status, _, body) = request(&web_app.core(), "HEAD", &path).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, ""));
    }
}

#[tokio::test]
async fn missing_files_and_paths_outside_the_folder_are_not_served() {
    let web_app = BuiltWebApp::new();
    let core = web_app.core();
    let not_found = error(404, "unknown_operation");
    for path in ["/app/main-OLD12345.js", "/app/.env", "/app/media/x.svg"] {
        assert_eq!(send_to(&core, "GET", path).await, not_found, "{path}");
    }
    for path in [
        "/app/../secret",
        "/app/%2e%2e/secret",
        "/app/..%2fsecret",
        "/app//secret",
        "/app/%ff",
    ] {
        let (_, _, body) = request(&core, "GET", path).await;
        assert!(!body.contains("SECRET"), "{path}");
    }
    let (status, _, _) = request(&core, "POST", "/app/").await;
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
}

#[tokio::test]
async fn api_answers_as_without_the_web_app() {
    let web_app = BuiltWebApp::new();
    let core = web_app.core();
    for (method, path, expected) in [
        ("GET", "/unknown", error(404, "unknown_operation")),
        ("POST", "/status", error(404, "unknown_operation")),
        ("GET", "/me", error(401, "not_signed_in")),
    ] {
        assert_eq!(send_to(&core, method, path).await, expected, "{path}");
    }
}

#[tokio::test]
async fn log_names_only_the_route_of_a_page() {
    let web_app = BuiltWebApp::new();
    let log = LogBuffer::default();
    let guard = log.capture();
    request(&web_app.core(), "GET", "/app/checklists/SECRET").await;
    drop(guard);
    let text = log.text();
    assert!(text.contains(r#""route":"/app/{*path}""#), "{text}");
    assert!(!text.contains("SECRET"), "{text}");
}

#[test]
fn folder_without_a_start_page_is_refused() {
    let web_app = BuiltWebApp::new();
    assert!(WebApp::load(&web_app.0.join("web/media")).is_err());
    assert!(WebApp::load(&web_app.0.join("missing")).is_err());
}
