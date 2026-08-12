use crate::ServerState;
use crate::auth::{Authenticated, sees_all_projects};
use crate::error::{ApiError, ApiResult};
use crate::routes::filters::{clean, push_text_filter, push_uuid_filter, validate_all};
use crate::users::{Action, User, require};
use axum::Json;
use axum::extract::State;
use axum_extra::extract::Query;
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::QueryBuilder;
use uuid::Uuid;

const MAX_LIMIT: i64 = 500;
const DEFAULT_LIMIT: i64 = 100;
const DEFAULT_LOOKBACK_DAYS: i64 = 30;
const MIN_SEARCH_LENGTH: usize = 3;

const VALID_STATUSES: [&str; 4] = ["init", "success", "failure", "log"];
const VALID_OUTCOMES: [&str; 3] = ["succeeded", "failed", "open"];

#[derive(Deserialize, Default, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum TimeSource {
    #[default]
    Sender,
    Received,
}

impl TimeSource {
    fn column(&self) -> &'static str {
        match self {
            TimeSource::Sender => "timestamp",
            TimeSource::Received => "created_at",
        }
    }
}

fn encode_cursor(ts: DateTime<Utc>, id: Uuid) -> String {
    format!("{}_{}", ts.timestamp_micros(), id)
}

fn decode_cursor(cursor: &str) -> ApiResult<(DateTime<Utc>, Uuid)> {
    let (micros, id) = cursor
        .split_once('_')
        .ok_or_else(|| ApiError::BadRequest("malformed cursor".into()))?;

    let micros: i64 = micros
        .parse()
        .map_err(|_| ApiError::BadRequest("malformed cursor".into()))?;

    let ts = DateTime::from_timestamp_micros(micros)
        .ok_or_else(|| ApiError::BadRequest("malformed cursor".into()))?;

    let id = Uuid::parse_str(id).map_err(|_| ApiError::BadRequest("malformed cursor".into()))?;

    Ok((ts, id))
}

fn encode_run_cursor(ts: DateTime<Utc>, run_id: &str) -> String {
    format!("{}_{}", ts.timestamp_micros(), run_id)
}

fn decode_run_cursor(cursor: &str) -> ApiResult<(DateTime<Utc>, String)> {
    let (micros, run_id) = cursor
        .split_once('_')
        .ok_or_else(|| ApiError::BadRequest("malformed cursor".into()))?;

    let micros: i64 = micros
        .parse()
        .map_err(|_| ApiError::BadRequest("malformed cursor".into()))?;

    let ts = DateTime::from_timestamp_micros(micros)
        .ok_or_else(|| ApiError::BadRequest("malformed cursor".into()))?;

    Ok((ts, run_id.to_string()))
}

fn parse_metadata_filter(raw: &str) -> ApiResult<Value> {
    let value: Value = serde_json::from_str(raw)
        .map_err(|e| ApiError::BadRequest(format!("metadata must be valid json: {e}")))?;

    if !value.is_object() {
        return Err(ApiError::BadRequest(
            "metadata must be a json object".into(),
        ));
    }

    Ok(value)
}

fn build_tsquery(raw: &str) -> ApiResult<String> {
    let words: Vec<String> = raw
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_lowercase())
        .collect();

    if words.is_empty() {
        return Err(ApiError::BadRequest(
            "search must contain at least one word".into(),
        ));
    }

    let last = words.len() - 1;
    let terms: Vec<String> = words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            if i == last {
                format!("{w}:*")
            } else {
                w.clone()
            }
        })
        .collect();

    Ok(terms.join(" & "))
}

fn build_like_pattern(raw: &str) -> String {
    format!(
        "%{}%",
        raw.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    )
}

pub(crate) async fn authorise_project(
    state: &ServerState,
    user: &User,
    project_id: Uuid,
) -> ApiResult<()> {
    require(user.role, Action::ViewEvents)?;

    if sees_all_projects(user.role) {
        return Ok(());
    }

    let member: Option<(Uuid,)> = sqlx::query_as(
        "SELECT project_id FROM project_memberships \
          WHERE user_id = $1 AND project_id = $2",
    )
    .bind(user.id)
    .bind(project_id)
    .fetch_optional(&state.db)
    .await?;

    member.map(|_| ()).ok_or(ApiError::NotFound("project"))
}

#[derive(Deserialize)]
pub struct EventQuery {
    pub project_id: Uuid,
    #[serde(default)]
    pub service_id: Vec<Uuid>,
    #[serde(default)]
    pub service_id_not: Vec<Uuid>,
    pub run_id: Option<String>,
    #[serde(default)]
    pub status: Vec<String>,
    #[serde(default)]
    pub status_not: Vec<String>,
    pub metadata: Option<String>,
    pub search: Option<String>,
    pub contains: Option<String>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    #[serde(default)]
    pub time_source: TimeSource,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Serialize)]
pub struct EventRecord {
    pub id: Uuid,
    pub service_id: Uuid,
    pub run_id: String,
    pub sequence_number: i64,
    pub status: String,
    pub message: Option<String>,
    pub line_count: i32,
    pub metadata: Value,
    pub timestamp: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
    pub tombstoned: bool,
}

#[derive(Serialize)]
pub struct EventPage {
    pub events: Vec<EventRecord>,
    pub next_cursor: Option<String>,
}

pub async fn list_events(
    State(state): State<ServerState>,
    Authenticated(user): Authenticated,
    Query(params): Query<EventQuery>,
) -> ApiResult<Json<EventPage>> {
    authorise_project(&state, &user, params.project_id).await?;

    validate_all(&params.status, &VALID_STATUSES, "status")?;
    validate_all(&params.status_not, &VALID_STATUSES, "status")?;

    let limit = params.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let time_col = params.time_source.column();

    let from = params
        .from
        .unwrap_or_else(|| Utc::now() - TimeDelta::days(DEFAULT_LOOKBACK_DAYS));

    let mut qb = QueryBuilder::new(
        "SELECT e.id, e.service_id, e.run_id, e.sequence_number, e.status, \
                e.message, e.line_count, e.metadata, e.timestamp, e.created_at, \
                (e.content_salt IS NULL) AS tombstoned \
           FROM events e \
           JOIN services s ON s.id = e.service_id \
          WHERE s.project_id = ",
    );
    qb.push_bind(params.project_id);

    qb.push(format!(" AND e.{time_col} >= "));
    qb.push_bind(from);

    if let Some(to) = params.to {
        qb.push(format!(" AND e.{time_col} <= "));
        qb.push_bind(to);
    }

    push_uuid_filter(
        &mut qb,
        "e.service_id",
        &params.service_id,
        &params.service_id_not,
    );
    push_text_filter(
        &mut qb,
        "e.status",
        clean(&params.status),
        clean(&params.status_not),
    );

    if let Some(run_id) = &params.run_id {
        qb.push(" AND e.run_id = ");
        qb.push_bind(run_id);
    }

    if let Some(raw) = &params.metadata {
        let filter = parse_metadata_filter(raw)?;
        qb.push(" AND e.metadata @> ");
        qb.push_bind(filter);
    }

    if let Some(raw) = &params.search {
        if raw.trim().len() < MIN_SEARCH_LENGTH {
            return Err(ApiError::BadRequest(format!(
                "search must be at least {MIN_SEARCH_LENGTH} characters"
            )));
        }

        let tsquery = build_tsquery(raw)?;
        qb.push(" AND e.search_vector @@ to_tsquery('english', ");
        qb.push_bind(tsquery);
        qb.push(")");
    }

    if let Some(raw) = &params.contains {
        if !state.capabilities.trigram {
            return Err(ApiError::FeatureUnavailable {
                feature: "substring search",
                reason: "pg_trgm is not installed on this database",
            });
        }

        if raw.trim().len() < MIN_SEARCH_LENGTH {
            return Err(ApiError::BadRequest(format!(
                "contains must be at least {MIN_SEARCH_LENGTH} characters"
            )));
        }

        qb.push(" AND e.message ILIKE ");
        qb.push_bind(build_like_pattern(raw));
    }

    if let Some(cursor) = &params.cursor {
        let (ts, id) = decode_cursor(cursor)?;
        qb.push(format!(" AND (e.{time_col}, e.id) < ("));
        qb.push_bind(ts);
        qb.push(", ");
        qb.push_bind(id);
        qb.push(")");
    }

    qb.push(format!(" ORDER BY e.{time_col} DESC, e.id DESC LIMIT "));
    qb.push_bind(limit + 1);

    let rows: Vec<(
        Uuid,
        Uuid,
        String,
        i64,
        String,
        Option<String>,
        i32,
        Value,
        DateTime<Utc>,
        DateTime<Utc>,
        bool,
    )> = qb.build_query_as().fetch_all(&state.db).await?;

    let has_more = rows.len() as i64 > limit;

    let events: Vec<EventRecord> = rows
        .into_iter()
        .take(limit as usize)
        .map(
            |(
                id,
                service_id,
                run_id,
                sequence_number,
                status,
                message,
                line_count,
                metadata,
                timestamp,
                created_at,
                tombstoned,
            )| EventRecord {
                id,
                service_id,
                run_id,
                sequence_number,
                status,
                message,
                line_count,
                metadata,
                timestamp,
                created_at,
                tombstoned,
            },
        )
        .collect();

    let next_cursor = if has_more {
        events.last().map(|e| {
            let sort_ts = match params.time_source {
                TimeSource::Sender => e.timestamp,
                TimeSource::Received => e.created_at,
            };
            encode_cursor(sort_ts, e.id)
        })
    } else {
        None
    };

    Ok(Json(EventPage {
        events,
        next_cursor,
    }))
}

#[derive(Deserialize)]
pub struct RunQuery {
    pub project_id: Uuid,
    #[serde(default)]
    pub service_id: Vec<Uuid>,
    #[serde(default)]
    pub service_id_not: Vec<Uuid>,
    pub metadata: Option<String>,
    pub search: Option<String>,
    pub contains: Option<String>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    #[serde(default)]
    pub time_source: TimeSource,
    #[serde(default)]
    pub outcome: Vec<String>,
    #[serde(default)]
    pub outcome_not: Vec<String>,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Serialize)]
pub struct RunRecord {
    pub run_id: String,
    pub service_id: Uuid,
    pub outcome: String,
    pub event_count: i64,
    pub log_count: i64,
    pub started_at: Option<DateTime<Utc>>,
    pub first_event_at: DateTime<Utc>,
    pub last_event_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct RunPage {
    pub runs: Vec<RunRecord>,
    pub next_cursor: Option<String>,
}

pub async fn list_runs(
    State(state): State<ServerState>,
    Authenticated(user): Authenticated,
    Query(params): Query<RunQuery>,
) -> ApiResult<Json<RunPage>> {
    authorise_project(&state, &user, params.project_id).await?;

    validate_all(&params.outcome, &VALID_OUTCOMES, "outcome")?;
    validate_all(&params.outcome_not, &VALID_OUTCOMES, "outcome")?;

    let limit = params.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let time_col = params.time_source.column();

    let from = params
        .from
        .unwrap_or_else(|| Utc::now() - TimeDelta::days(DEFAULT_LOOKBACK_DAYS));

    let mut qb = QueryBuilder::new(
        "SELECT e.run_id, \
                e.service_id, \
                CASE WHEN bool_or(e.status = 'failure') THEN 'failed' \
                     WHEN bool_or(e.status = 'success') THEN 'succeeded' \
                     ELSE 'open' END AS outcome, \
                count(*) AS event_count, \
                count(*) FILTER (WHERE e.status = 'log') AS log_count, \
                min(e.timestamp) FILTER (WHERE e.status = 'init') AS started_at, \
                min(e.",
    );
    qb.push(time_col);
    qb.push(") AS first_event_at, max(e.");
    qb.push(time_col);
    qb.push(
        ") AS last_event_at \
           FROM events e \
           JOIN services s ON s.id = e.service_id \
          WHERE s.project_id = ",
    );
    qb.push_bind(params.project_id);

    qb.push(format!(" AND e.{time_col} >= "));
    qb.push_bind(from);

    if let Some(to) = params.to {
        qb.push(format!(" AND e.{time_col} <= "));
        qb.push_bind(to);
    }

    push_uuid_filter(
        &mut qb,
        "e.service_id",
        &params.service_id,
        &params.service_id_not,
    );

    if let Some(raw) = &params.metadata {
        let filter = parse_metadata_filter(raw)?;
        qb.push(" AND e.metadata @> ");
        qb.push_bind(filter);
    }

    if let Some(raw) = &params.search {
        if raw.trim().len() < MIN_SEARCH_LENGTH {
            return Err(ApiError::BadRequest(format!(
                "search must be at least {MIN_SEARCH_LENGTH} characters"
            )));
        }

        let tsquery = build_tsquery(raw)?;
        qb.push(" AND e.search_vector @@ to_tsquery('english', ");
        qb.push_bind(tsquery);
        qb.push(")");
    }

    if let Some(raw) = &params.contains {
        if !state.capabilities.trigram {
            return Err(ApiError::FeatureUnavailable {
                feature: "substring search",
                reason: "pg_trgm is not installed on this database",
            });
        }

        if raw.trim().len() < MIN_SEARCH_LENGTH {
            return Err(ApiError::BadRequest(format!(
                "contains must be at least {MIN_SEARCH_LENGTH} characters"
            )));
        }

        qb.push(" AND e.message ILIKE ");
        qb.push_bind(build_like_pattern(raw));
    }

    qb.push(" GROUP BY e.run_id, e.service_id");

    let mut has_having = false;

    const OUTCOME_CASE: &str = "CASE WHEN bool_or(e.status = 'failure') THEN 'failed' \
                                      WHEN bool_or(e.status = 'success') THEN 'succeeded' \
                                      ELSE 'open' END";

    if let Some(values) = clean(&params.outcome) {
        qb.push(format!(" HAVING {OUTCOME_CASE} = ANY("));
        qb.push_bind(values);
        qb.push("::text[])");
        has_having = true;
    }

    if let Some(values) = clean(&params.outcome_not) {
        qb.push(if has_having {
            format!(" AND {OUTCOME_CASE} <> ALL(")
        } else {
            format!(" HAVING {OUTCOME_CASE} <> ALL(")
        });
        qb.push_bind(values);
        qb.push("::text[])");
        has_having = true;
    }

    if let Some(cursor) = &params.cursor {
        let (ts, run_id) = decode_run_cursor(cursor)?;
        qb.push(if has_having {
            " AND (max(e."
        } else {
            " HAVING (max(e."
        });
        qb.push(time_col);
        qb.push("), e.run_id) < (");
        qb.push_bind(ts);
        qb.push(", ");
        qb.push_bind(run_id);
        qb.push(")");
    }

    qb.push(format!(
        " ORDER BY max(e.{time_col}) DESC, e.run_id DESC LIMIT "
    ));
    qb.push_bind(limit + 1);

    let rows: Vec<(
        String,
        Uuid,
        String,
        i64,
        i64,
        Option<DateTime<Utc>>,
        DateTime<Utc>,
        DateTime<Utc>,
    )> = qb.build_query_as().fetch_all(&state.db).await?;

    let has_more = rows.len() as i64 > limit;

    let runs: Vec<RunRecord> = rows
        .into_iter()
        .take(limit as usize)
        .map(
            |(
                run_id,
                service_id,
                outcome,
                event_count,
                log_count,
                started_at,
                first_event_at,
                last_event_at,
            )| RunRecord {
                run_id,
                service_id,
                outcome,
                event_count,
                log_count,
                started_at,
                first_event_at,
                last_event_at,
            },
        )
        .collect();

    let next_cursor = if has_more {
        runs.last()
            .map(|r| encode_run_cursor(r.last_event_at, &r.run_id))
    } else {
        None
    };

    Ok(Json(RunPage { runs, next_cursor }))
}
