use crate::ServerState;
use crate::auth::Authenticated;
use crate::error::{ApiError, ApiResult};
use crate::users::{Action, require};
use axum::Json;
use axum::extract::{Query, State};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::QueryBuilder;

const MAX_LIMIT: i64 = 500;
const DEFAULT_LIMIT: i64 = 100;

#[derive(Deserialize)]
pub struct AuditQuery {
    pub action: Option<String>,
    pub actor_email: Option<String>,
    pub target_id: Option<String>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub cursor: Option<i64>,
    pub limit: Option<i64>,
}

#[derive(Serialize)]
pub struct AuditRecord {
    pub sequence_number: i64,
    pub actor_email: Option<String>,
    pub action: String,
    pub target_id: String,
    pub details: Value,
    pub timestamp: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct AuditPage {
    pub entries: Vec<AuditRecord>,
    pub next_cursor: Option<i64>,
}

pub async fn list(
    State(state): State<ServerState>,
    Authenticated(user): Authenticated,
    Query(params): Query<AuditQuery>,
) -> ApiResult<Json<AuditPage>> {
    require(user.role, Action::ManageUsers)?;

    if let (Some(from), Some(to)) = (params.from, params.to) {
        if to < from {
            return Err(ApiError::BadRequest("`to` is earlier than `from`".into()));
        }
    }

    let limit = params.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);

    let mut qb = QueryBuilder::new(
        "SELECT sequence_number, actor_email, action, target_id, details, timestamp \
           FROM audit_log WHERE TRUE",
    );

    if let Some(action) = &params.action {
        qb.push(" AND action = ");
        qb.push_bind(action);
    }

    if let Some(email) = &params.actor_email {
        qb.push(" AND actor_email = ");
        qb.push_bind(email.trim().to_lowercase());
    }

    if let Some(target) = &params.target_id {
        qb.push(" AND target_id = ");
        qb.push_bind(target);
    }

    if let Some(from) = params.from {
        qb.push(" AND timestamp >= ");
        qb.push_bind(from);
    }

    if let Some(to) = params.to {
        qb.push(" AND timestamp <= ");
        qb.push_bind(to);
    }

    if let Some(cursor) = params.cursor {
        qb.push(" AND sequence_number < ");
        qb.push_bind(cursor);
    }

    qb.push(" ORDER BY sequence_number DESC LIMIT ");
    qb.push_bind(limit + 1);

    let rows: Vec<(i64, Option<String>, String, String, Value, DateTime<Utc>)> =
        qb.build_query_as().fetch_all(&state.db).await?;

    let has_more = rows.len() as i64 > limit;

    let entries: Vec<AuditRecord> = rows
        .into_iter()
        .take(limit as usize)
        .map(
            |(sequence_number, actor_email, action, target_id, details, timestamp)| AuditRecord {
                sequence_number,
                actor_email,
                action,
                target_id,
                details,
                timestamp,
            },
        )
        .collect();

    let next_cursor = if has_more {
        entries.last().map(|e| e.sequence_number)
    } else {
        None
    };

    Ok(Json(AuditPage {
        entries,
        next_cursor,
    }))
}
