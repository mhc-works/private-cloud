use axum::Json;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::{AppState, ErrorCode, ErrorResponse, JsonBody};
use crate::session::VerifiedSession;
use crate::sync::{self, Changes, PushResult, PushedRevision};

/// Several Revisions fit into one request, because nginx limits the number of requests. nginx has the same limit.
pub const PUSH_BODY_LIMIT_BYTES: usize = 1024 * 1024;
const MAXIMUM_REVISIONS_PER_PUSH: usize = 100;

#[derive(Deserialize, ToSchema)]
pub struct PushRequest {
    /// In the order in which the device made them.
    #[schema(max_items = 100)]
    revisions: Vec<PushedRevision>,
}

#[derive(Serialize, ToSchema)]
pub struct PushResponse {
    /// One result per Revision, in the order of the request.
    results: Vec<PushResult>,
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ChangesQuery {
    /// `last_change` of the previous answer. Without it the answer starts with the first Item.
    #[serde(default)]
    #[param(minimum = 0)]
    since: i64,
}

/// Send Revisions of Items
///
/// At most 1 MB. A Revision that the Core rejects does not stop the others. After an error the device sends the same
/// request again.
#[utoipa::path(
    post,
    path = "/sync/push",
    request_body = PushRequest,
    responses(
        (status = 200, description = "What happened to each Revision", body = PushResponse),
        (status = 400, description = "`invalid_input`: also more than 100 Revisions or 1 MB", body = ErrorResponse),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database", body = ErrorResponse),
    )
)]
pub async fn push_revisions(
    State(state): State<AppState>,
    session: VerifiedSession,
    JsonBody(request): JsonBody<PushRequest>,
) -> Result<Json<PushResponse>, ErrorCode> {
    if request.revisions.len() > MAXIMUM_REVISIONS_PER_PUSH {
        return Err(ErrorCode::InvalidInput);
    }
    let results = sync::push(&state.database, session, &request.revisions).await?;
    Ok(Json(PushResponse { results }))
}

/// Fetch the Items that changed
///
/// In pages, the oldest change first.
#[utoipa::path(
    get,
    path = "/sync/changes",
    params(ChangesQuery),
    responses(
        (status = 200, description = "The changed Items", body = Changes),
        (status = 400, description = "`invalid_input`", body = ErrorResponse),
        (status = 401, description = "`not_signed_in`", body = ErrorResponse),
        (status = 503, description = "`unavailable`: no database", body = ErrorResponse),
    )
)]
pub async fn list_changes(
    State(state): State<AppState>,
    session: VerifiedSession,
    query: Result<Query<ChangesQuery>, QueryRejection>,
) -> Result<Json<Changes>, ErrorCode> {
    let since = query
        .ok()
        .map(|Query(query)| query.since)
        .filter(|since| *since >= 0)
        .ok_or(ErrorCode::InvalidInput)?;
    Ok(Json(sync::changes(&state.database, session, since).await?))
}
