use crate::ServerState;
use crate::auth::Authenticated;
use crate::error::{ApiError, ApiResult};
use crate::routes::filters::{clean, clean_lower, push_text_filter};
use crate::users::{Action, require};
use axum::Json;
use axum::extract::State;
use axum_extra::extract::Query;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Postgres, QueryBuilder};

const MAX_LIMIT: i64 = 500;
const DEFAULT_LIMIT: i64 = 100;
const NO_ACTOR: &str = "none";

#[derive(Deserialize)]
pub struct AuditQuery {
    #[serde(default)]
    pub action: Vec<String>,
    #[serde(default)]
    pub action_not: Vec<String>,
    #[serde(default)]
    pub actor_email: Vec<String>,
    #[serde(default)]
    pub actor_email_not: Vec<String>,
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

fn split_no_actor(values: Option<Vec<String>>) -> (Option<Vec<String>>, bool) {
    let Some(values) = values else {
        return (None, false);
    };

    let wants_null = values.iter().any(|v| v == NO_ACTOR);
    let rest: Vec<String> = values.into_iter().filter(|v| v != NO_ACTOR).collect();

    ((!rest.is_empty()).then_some(rest), wants_null)
}

fn push_actor_filter(
    qb: &mut QueryBuilder<Postgres>,
    include: Option<Vec<String>>,
    exclude: Option<Vec<String>>,
) {
    let (include, include_null) = split_no_actor(include);
    let (exclude, exclude_null) = split_no_actor(exclude);

    match (include, include_null) {
        (Some(values), true) => {
            qb.push(" AND (actor_email IS NULL OR actor_email = ANY(");
            qb.push_bind(values);
            qb.push("::text[]))");
        }
        (Some(values), false) => {
            qb.push(" AND actor_email = ANY(");
            qb.push_bind(values);
            qb.push("::text[])");
        }
        (None, true) => {
            qb.push(" AND actor_email IS NULL");
        }
        (None, false) => {}
    }

    match (exclude, exclude_null) {
        (Some(values), true) => {
            qb.push(" AND actor_email IS NOT NULL AND actor_email <> ALL(");
            qb.push_bind(values);
            qb.push("::text[])");
        }
        (Some(values), false) => {
            qb.push(" AND (actor_email IS NULL OR actor_email <> ALL(");
            qb.push_bind(values);
            qb.push("::text[]))");
        }
        (None, true) => {
            qb.push(" AND actor_email IS NOT NULL");
        }
        (None, false) => {}
    }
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

    push_text_filter(
        &mut qb,
        "action",
        clean(&params.action),
        clean(&params.action_not),
    );

    push_actor_filter(
        &mut qb,
        clean_lower(&params.actor_email),
        clean_lower(&params.actor_email_not),
    );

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
