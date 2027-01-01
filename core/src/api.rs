//! The HTTP API. The types and handlers here are the source of the contract `vertrag/openapi.yaml`.

mod asset_links;
mod backup;
mod confirmation;
mod error;
mod recovery;
mod registration;
mod session;
mod setup;
mod sign_in;
mod status;
mod sync;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{DefaultBodyLimit, MatchedPath, Request, State};
use axum::http::{HeaderMap, Method, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use utoipa::OpenApi;
use utoipa::openapi::security::{Http, HttpAuthScheme, SecurityRequirement, SecurityScheme};
use utoipa_axum::router::{OpenApiRouter, UtoipaMethodRouterExt};
use utoipa_axum::routes;
use webauthn_rs_core::proto::AuthenticationState;

use confirmation::ConfirmationCeremony;
pub use error::{ErrorCode, ErrorResponse, JsonBody};
use registration::RegistrationCeremony;

use crate::ceremony::CeremonyStore;
use crate::database::Database;
use crate::passkey::Passkeys;
use crate::session::VerifiedSession;
use crate::web_app::{self, WebApp};

/// The largest expected body is the answer of a passkey, a few KB. Only `POST /sync/push` has a limit of its own.
const REQUEST_BODY_LIMIT_BYTES: usize = 64 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct AppState {
    database: Database,
    passkeys: Arc<Passkeys>,
    setup_ceremonies: Arc<CeremonyStore<RegistrationCeremony>>,
    recovery_ceremonies: Arc<CeremonyStore<RegistrationCeremony>>,
    sign_in_ceremonies: Arc<CeremonyStore<AuthenticationState>>,
    confirmation_ceremonies: Arc<CeremonyStore<ConfirmationCeremony>>,
}

impl AppState {
    fn new(database: Database, passkeys: Passkeys) -> Self {
        Self {
            database,
            passkeys: Arc::new(passkeys),
            setup_ceremonies: Arc::new(CeremonyStore::new()),
            recovery_ceremonies: Arc::new(CeremonyStore::new()),
            sign_in_ceremonies: Arc::new(CeremonyStore::new()),
            confirmation_ceremonies: Arc::new(CeremonyStore::new()),
        }
    }
}

/// `security` applies to every operation that does not declare its own.
#[derive(OpenApi)]
#[openapi(
    info(
        title = "Private Cloud Core",
        description = "The one API of the Core. Generated from the Rust types in `core/`; do not edit.\n\nEvery operation needs a Session (`Authorization: Bearer <token>`) unless it declares an empty security requirement."
    ),
    components(schemas(ErrorResponse, ErrorCode)),
    security(("session" = [])),
    modifiers(&ContractDetails)
)]
struct Contract;

struct ContractDetails;

impl utoipa::Modify for ContractDetails {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        openapi.info.license = None; // the package has none; utoipa would write an empty name
        openapi
            .components
            .get_or_insert_default()
            .add_security_scheme(
                "session",
                SecurityScheme::Http(Http::new(HttpAuthScheme::Bearer)),
            );
    }
}

/// All operations of the Core. An operation is public only if it declares `security(())`.
fn operations() -> OpenApiRouter<AppState> {
    OpenApiRouter::with_openapi(Contract::openapi())
        .routes(routes!(status::get_status))
        .routes(routes!(asset_links::get_asset_links))
        .routes(routes!(setup::begin_setup))
        .routes(routes!(setup::complete_setup))
        .routes(routes!(recovery::begin_recovery))
        .routes(routes!(recovery::complete_recovery))
        .routes(routes!(sign_in::begin_sign_in))
        .routes(routes!(sign_in::complete_sign_in))
        .routes(routes!(session::get_me))
        .routes(routes!(session::list_sessions))
        .routes(routes!(session::end_session))
        .routes(routes!(session::sign_out))
        .routes(
            routes!(sync::push_revisions).layer(DefaultBodyLimit::max(sync::PUSH_BODY_LIMIT_BYTES)),
        )
        .routes(routes!(sync::list_changes))
        .routes(routes!(confirmation::begin_confirmation))
        .routes(routes!(backup::get_backup))
        .routes(routes!(backup::change_backup_settings))
        .routes(routes!(backup::create_backup_password))
        .routes(routes!(backup::confirm_backup_password))
        .routes(routes!(backup::choose_backup_disk))
        .routes(routes!(backup::reload_backup_disks))
        .routes(routes!(backup::change_backup_provider))
        .routes(routes!(backup::check_backup_provider))
        .routes(routes!(backup::change_backup_healthchecks))
        .routes(routes!(backup::run_backup))
}

pub fn openapi() -> utoipa::openapi::OpenApi {
    operations().into_openapi()
}

pub fn router(database: Database, passkeys: Passkeys, web_app: Option<WebApp>) -> Router {
    build_router(operations(), AppState::new(database, passkeys), web_app)
}

fn build_router(
    operations: OpenApiRouter<AppState>,
    state: AppState,
    web_app: Option<WebApp>,
) -> Router {
    let (router, openapi) = operations.split_for_parts();
    router
        .layer(DefaultBodyLimit::max(REQUEST_BODY_LIMIT_BYTES))
        .layer(middleware::from_fn_with_state(
            (
                Arc::new(access_by_operation(&openapi)),
                state.database.clone(),
            ),
            check_access,
        ))
        // After `check_access`, which knows only operations of the contract. The files hold no data of a User.
        .merge(web_app.map(web_app::router).unwrap_or_default())
        .fallback(async || ErrorCode::UnknownOperation)
        .layer(middleware::from_fn(answer_and_log))
        .with_state(state)
}

#[derive(Clone, Copy)]
enum Access {
    Public,
    Session,
}

type AccessByOperation = HashMap<(Method, String), Access>;

fn access_by_operation(openapi: &utoipa::openapi::OpenApi) -> AccessByOperation {
    let public = SecurityRequirement::default();
    let mut access_by_operation = HashMap::new();
    for (path, item) in &openapi.paths.paths {
        for (method, operation) in [
            (Method::GET, &item.get),
            (Method::POST, &item.post),
            (Method::PUT, &item.put),
            (Method::PATCH, &item.patch),
            (Method::DELETE, &item.delete),
        ] {
            let Some(operation) = operation else { continue };
            let is_public = operation
                .security
                .as_ref()
                .is_some_and(|requirements| requirements.contains(&public));
            let access = if is_public {
                Access::Public
            } else {
                Access::Session
            };
            access_by_operation.insert((method, path.clone()), access);
        }
    }
    access_by_operation
}

/// Lets a request through only to an operation of the contract, and without a Session only to a public one.
/// It runs before the body is read.
async fn check_access(
    State((access_by_operation, database)): State<(Arc<AccessByOperation>, Database)>,
    matched_path: Option<MatchedPath>,
    mut request: Request,
    next: Next,
) -> Response {
    let method = match request.method() {
        &Method::HEAD => Method::GET, // axum answers HEAD with the GET handler
        method => method.clone(),
    };
    let access = matched_path.and_then(|path| {
        access_by_operation
            .get(&(method, path.as_str().to_owned()))
            .copied()
    });
    match access {
        Some(Access::Public) => next.run(request).await,
        Some(Access::Session) => match verified_session(&database, request.headers()).await {
            Ok(session) => {
                request.extensions_mut().insert(session);
                next.run(request).await
            }
            Err(code) => code.into_response(),
        },
        None => ErrorCode::UnknownOperation.into_response(),
    }
}

async fn verified_session(
    database: &Database,
    headers: &HeaderMap,
) -> Result<VerifiedSession, ErrorCode> {
    let token = bearer_token(headers).ok_or(ErrorCode::NotSignedIn)?;
    crate::session::verify(database, token)
        .await?
        .ok_or(ErrorCode::NotSignedIn)
}

fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let authorization = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = authorization.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then_some(token)
}

/// Logs every request and turns a panic or a hanging handler into an error code.
async fn answer_and_log(
    matched_path: Option<MatchedPath>,
    request: Request,
    next: Next,
) -> Response {
    let started_at = Instant::now();
    let method = request.method().clone();
    let mut handler = tokio::spawn(next.run(request));
    let response = match tokio::time::timeout(REQUEST_TIMEOUT, &mut handler).await {
        Ok(Ok(response)) => response,
        Ok(Err(_panic)) => ErrorCode::Internal.into_response(),
        Err(_elapsed) => {
            handler.abort();
            ErrorCode::Unavailable.into_response()
        }
    };
    tracing::info!(
        method = method.as_str(),
        route = matched_path.as_ref().map_or("unknown", MatchedPath::as_str),
        status = response.status().as_u16(),
        duration_ms = u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX),
        "request"
    );
    response
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use axum::body::{Body, to_bytes};
    use axum::http::{StatusCode, header};
    use serde::Deserialize;
    use tower::ServiceExt;

    use super::*;

    /// Declares nothing about access, like an operation whose author forgot it.
    #[utoipa::path(get, path = "/undeclared")]
    async fn undeclared() {}

    #[utoipa::path(get, path = "/panicking", security(()))]
    async fn panicking() {
        panic!("SECRET");
    }

    #[derive(Deserialize)]
    struct Probe {
        _name: String,
    }

    #[utoipa::path(post, path = "/with-body", security(()))]
    async fn with_body(JsonBody(_): JsonBody<Probe>) {}

    #[utoipa::path(post, path = "/protected-with-body")]
    async fn protected_with_body(JsonBody(_): JsonBody<Probe>) {}

    async fn answer(method: Method, uri: &str, body: String) -> (StatusCode, String) {
        let operations = operations()
            .routes(routes!(undeclared))
            .routes(routes!(panicking))
            .routes(routes!(with_body))
            .routes(routes!(protected_with_body))
            // A route that bypasses the contract
            .route("/undocumented", axum::routing::get(|| async { "SECRET" }));
        let database = Database::new("postgres://core@127.0.0.1:1/core".parse().unwrap());
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body))
            .unwrap();
        let passkeys = Passkeys::new(&"core.example.org".parse().unwrap(), Vec::new()).unwrap();
        let response = build_router(operations, AppState::new(database, passkeys), None)
            .oneshot(request)
            .await
            .unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    }

    async fn assert_error(method: Method, uri: &str, body: &str, status: u16, code: &str) {
        let (actual_status, actual_body) = answer(method, uri, body.to_owned()).await;
        assert_eq!(actual_status.as_u16(), status, "{uri}");
        assert_eq!(actual_body, format!(r#"{{"error":"{code}"}}"#), "{uri}");
    }

    #[tokio::test]
    async fn operation_without_declared_access_needs_a_session() {
        assert_error(Method::GET, "/undeclared", "", 401, "not_signed_in").await;
    }

    #[tokio::test]
    async fn session_is_checked_before_the_body_is_read() {
        assert_error(
            Method::POST,
            "/protected-with-body",
            "{",
            401,
            "not_signed_in",
        )
        .await;
    }

    #[tokio::test]
    async fn route_outside_the_contract_is_not_reachable() {
        assert_error(Method::GET, "/undocumented", "", 404, "unknown_operation").await;
    }

    #[tokio::test]
    async fn panic_answers_with_a_code() {
        assert_error(Method::GET, "/panicking", "", 500, "internal").await;
    }

    #[tokio::test]
    async fn broken_body_answers_with_a_code() {
        let too_large = format!(r#"{{"_name":"{}"}}"#, "a".repeat(REQUEST_BODY_LIMIT_BYTES));
        for body in ["", "{", "{}", &too_large] {
            assert_error(Method::POST, "/with-body", body, 400, "invalid_input").await;
        }
        let (status, _) = answer(Method::POST, "/with-body", r#"{"_name":"Ada"}"#.into()).await;
        assert_eq!(status, StatusCode::OK);
    }
}
