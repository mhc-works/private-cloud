use std::time::Duration;

use axum::Json;
use axum::extract::State;
use serde::Serialize;
use utoipa::ToSchema;

use super::AppState;
use crate::database::{Database, DatabaseError};
use crate::setup;

/// Shorter than the timeout of the health check, so a hanging database does not make the Core look dead.
const DATABASE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Serialize, ToSchema)]
pub struct StatusResponse {
    status: CoreStatus,
    database: DatabaseStatus,
    setup: SetupStatus,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum CoreStatus {
    Ok,
    Degraded,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum DatabaseStatus {
    Reachable,
    Unreachable,
}

/// `open`: there is no User yet. `unknown`: the database cannot tell.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum SetupStatus {
    Open,
    Completed,
    Unknown,
}

/// State of the Core and its database
///
/// Answers 200 as long as the Core itself runs, also without a database.
#[utoipa::path(
    get,
    path = "/status",
    security(()),
    responses((status = 200, description = "State of the Core", body = StatusResponse))
)]
pub async fn get_status(State(state): State<AppState>) -> Json<StatusResponse> {
    let setup_completed =
        tokio::time::timeout(DATABASE_TIMEOUT, is_setup_completed(&state.database))
            .await
            .unwrap_or(Err(DatabaseError::Connection));

    let (status, database, setup) = match setup_completed {
        Ok(completed) => (
            CoreStatus::Ok,
            DatabaseStatus::Reachable,
            if completed {
                SetupStatus::Completed
            } else {
                SetupStatus::Open
            },
        ),
        Err(error) => {
            tracing::warn!(error_kind = error.kind(), "{error}");
            match error {
                DatabaseError::Connection | DatabaseError::Authentication => (
                    CoreStatus::Degraded,
                    DatabaseStatus::Unreachable,
                    SetupStatus::Unknown,
                ),
                _ => (
                    CoreStatus::Degraded,
                    DatabaseStatus::Reachable,
                    SetupStatus::Unknown,
                ),
            }
        }
    };
    Json(StatusResponse {
        status,
        database,
        setup,
    })
}

async fn is_setup_completed(database: &Database) -> Result<bool, DatabaseError> {
    let mut transaction = database.begin_without_user().await?;
    setup::is_completed(&mut transaction).await
}
