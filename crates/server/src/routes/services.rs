use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::ServerState;
use crate::error::{ApiError, ApiResult};
use crate::keys;

#[derive(Deserialize)]
pub struct RegisterRequest {
    pub project_name: String,
    pub process_name: String,
}

#[derive(Serialize)]
pub struct RegisterResponse {
    pub service_id: Uuid,
    pub project_id: Uuid,
    pub api_key: String,
    pub warning: &'static str,
}

pub async fn register(
    State(state): State<ServerState>,
    headers: HeaderMap,
    Json(body): Json<RegisterRequest>,
) -> ApiResult<Json<RegisterResponse>> {
    check_admin_token(&state, &headers)?;

    let project_name = body.project_name.trim();
    let process_name = body.process_name.trim();

    if project_name.is_empty() || process_name.is_empty() {
        return Err(ApiError::BadRequest(
            "project_name and process_name must not be empty".into(),
        ));
    }

    let api_key = keys::generate_api_key();
    let api_key_hash = keys::hash_api_key(&api_key);

    let mut tx = state.db.begin().await?;

    let (project_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO projects (name) VALUES ($1) \
         ON CONFLICT (name) DO UPDATE SET updated_at = now() \
         RETURNING id",
    )
    .bind(project_name)
    .fetch_one(&mut *tx)
    .await?;

    let existing: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM services WHERE project_id = $1 AND process_name = $2")
            .bind(project_id)
            .bind(process_name)
            .fetch_optional(&mut *tx)
            .await?;

    if existing.is_some() {
        return Err(ApiError::BadRequest(format!(
            "process '{process_name}' is already registered under project '{project_name}'"
        )));
    }

    let (service_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO services (project_id, process_name, api_key_hash) \
         VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(project_id)
    .bind(process_name)
    .bind(&api_key_hash)
    .fetch_one(&mut *tx)
    .await?;

    tx.commit().await?;

    tracing::info!(
        %service_id,
        %project_id,
        process_name,
        "service registered"
    );

    Ok(Json(RegisterResponse {
        service_id,
        project_id,
        api_key,
        warning: "This key is shown once and cannot be recovered. Store it now.",
    }))
}

fn check_admin_token(state: &ServerState, headers: &HeaderMap) -> ApiResult<()> {
    let Some(expected) = state.config.admin_token.as_deref() else {
        return Ok(());
    };

    let provided = headers
        .get("x-admin-token")
        .and_then(|v| v.to_str().ok())
        .ok_or(ApiError::Unauthenticated)?;

    if keys::hashes_match(&keys::hash_api_key(provided), &keys::hash_api_key(expected)) {
        Ok(())
    } else {
        Err(ApiError::Forbidden)
    }
}
