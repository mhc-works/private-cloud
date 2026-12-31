//! Delivers the Web App below `/app/`, from the same image as the API, so both always have the same version.
//!
//! All files are in memory: no path of a request ever reaches the file system.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderName, HeaderValue, Uri, header};
use axum::middleware;
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;

use crate::api::ErrorCode;

const BASE_PATH: &str = "/app/";
const START_PAGE: &str = "index.html";
/// The build ends the name of a file with `-` and this many capital letters and digits, computed from its content.
const HASH_LENGTH: usize = 8;

/// Only our own scripts and our own Core. Angular adds the styles of its components at runtime, hence `unsafe-inline`.
const CONTENT_SECURITY_POLICY: HeaderValue = HeaderValue::from_static(
    "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self'; connect-src 'self'; \
     worker-src 'self'; manifest-src 'self'; base-uri 'self'; form-action 'none'; frame-ancestors 'none'; require-trusted-types-for 'script'; \
     trusted-types angular service-worker",
);

struct WebFile {
    content_type: &'static str,
    cache_control: &'static str,
    content: Bytes,
}

pub struct WebApp {
    /// By the path below `BASE_PATH`
    files: HashMap<String, WebFile>,
    start_page: WebFile,
}

impl WebApp {
    /// Reads the built Web App. Fails without a start page.
    pub fn load(folder: &Path) -> io::Result<Self> {
        let mut files = HashMap::new();
        add_files(folder, "", &mut files)?;
        let start_page = files.remove(START_PAGE).ok_or(io::ErrorKind::NotFound)?;
        Ok(Self { files, start_page })
    }

    /// An address without a file name belongs to a page, and the Web App itself decides what it shows there. The service
    /// worker asks for the start page by its name.
    fn file(&self, path: &str) -> Option<&WebFile> {
        self.files.get(path).or_else(|| {
            let last_part = path.rsplit('/').next().unwrap_or_default();
            (path == START_PAGE || !last_part.contains('.')).then_some(&self.start_page)
        })
    }
}

fn add_files(
    folder: &Path,
    path_prefix: &str,
    files: &mut HashMap<String, WebFile>,
) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| io::ErrorKind::InvalidData)?;
        let path = format!("{path_prefix}{name}");
        if entry.file_type()?.is_dir() {
            add_files(&entry.path(), &format!("{path}/"), files)?;
        } else {
            let file = WebFile {
                content_type: content_type(&name),
                cache_control: cache_control(&name),
                content: fs::read(entry.path())?.into(),
            };
            files.insert(path, file);
        }
    }
    Ok(())
}

fn content_type(file_name: &str) -> &'static str {
    match file_name.rsplit('.').next().unwrap_or_default() {
        "css" => "text/css; charset=utf-8",
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "txt" => "text/plain; charset=utf-8",
        "webmanifest" => "application/manifest+json",
        _ => "application/octet-stream",
    }
}

fn cache_control(file_name: &str) -> &'static str {
    if file_name == START_PAGE {
        return "no-store";
    }
    let has_hash = file_name
        .split_once('.')
        .and_then(|(stem, _)| stem.rsplit_once('-'))
        .is_some_and(|(_, hash)| {
            hash.len() == HASH_LENGTH
                && hash
                    .bytes()
                    .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
        });
    if has_hash {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    }
}

/// Outside the contract: these routes are for browsers, not for clients of the API.
pub fn router<S>(web_app: WebApp) -> Router<S> {
    Router::new()
        .route("/", get(redirect_to_start_page))
        .route("/app", get(redirect_to_start_page))
        .route("/app/", get(serve_file))
        .route("/app/{*path}", get(serve_file))
        .layer(middleware::map_response(add_security_headers))
        .with_state(Arc::new(web_app))
}

async fn redirect_to_start_page() -> Redirect {
    Redirect::temporary(BASE_PATH)
}

async fn serve_file(State(web_app): State<Arc<WebApp>>, uri: Uri) -> Response {
    let path = uri.path().strip_prefix(BASE_PATH).unwrap_or_default();
    let Some(file) = web_app.file(path) else {
        return ErrorCode::UnknownOperation.into_response();
    };
    (
        [
            (header::CONTENT_TYPE, file.content_type),
            (header::CACHE_CONTROL, file.cache_control),
        ],
        file.content.clone(),
    )
        .into_response()
}

async fn add_security_headers(mut response: Response) -> Response {
    let same_origin = HeaderValue::from_static("same-origin");
    response.headers_mut().extend([
        (header::CONTENT_SECURITY_POLICY, CONTENT_SECURITY_POLICY),
        (
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ),
        (
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ),
        (
            HeaderName::from_static("cross-origin-opener-policy"),
            same_origin.clone(),
        ),
        (
            HeaderName::from_static("cross-origin-resource-policy"),
            same_origin,
        ),
    ]);
    response
}
