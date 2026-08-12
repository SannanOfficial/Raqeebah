use crate::ServerState;
use crate::auth::Authenticated;
use crate::error::{ApiError, ApiResult};
use crate::routes::query::authorise_project;
use axum::Json;
use axum::extract::{Query, State};
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const DEFAULT_LOOKBACK_DAYS: i64 = 30;

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum BucketSource {
    #[default]
    Sender,
    Received,
}

impl BucketSource {
    fn as_str(&self) -> &'static str {
        match self {
            BucketSource::Sender => "sender",
            BucketSource::Received => "received",
        }
    }
}

#[derive(Deserialize)]
pub struct AnalyticsQuery {
    pub project_id: Uuid,
    pub service_id: Option<Uuid>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    #[serde(default)]
    pub bucket_source: BucketSource,
}

#[derive(Serialize)]
pub struct RollupBucket {
    pub bucket_hour: DateTime<Utc>,
    pub status: String,
    pub event_count: i64,
}

#[derive(Serialize)]
pub struct AnalyticsResponse {
    pub buckets: Vec<RollupBucket>,
    pub from: DateTime<Utc>,
    pub to: Option<DateTime<Utc>>,
    pub bucket_source: &'static str,
}

pub async fn overview(
    State(state): State<ServerState>,
    Authenticated(user): Authenticated,
    Query(params): Query<AnalyticsQuery>,
) -> ApiResult<Json<AnalyticsResponse>> {
    authorise_project(&state, &user, params.project_id).await?;

    let from = params
        .from
        .unwrap_or_else(|| Utc::now() - TimeDelta::days(DEFAULT_LOOKBACK_DAYS));

    if let Some(to) = params.to {
        if to < from {
            return Err(ApiError::BadRequest("`to` is earlier than `from`".into()));
        }
    }

    let rows: Vec<(DateTime<Utc>, String, i64)> = sqlx::query_as(
        "SELECT r.bucket_hour, r.status, sum(r.event_count)::bigint AS event_count \
           FROM event_rollups r \
           JOIN services s ON s.id = r.service_id \
          WHERE s.project_id = $1 \
            AND r.bucket_source = $2 \
            AND r.bucket_hour >= $3 \
            AND ($4::timestamptz IS NULL OR r.bucket_hour <= $4) \
            AND ($5::uuid IS NULL OR r.service_id = $5) \
          GROUP BY r.bucket_hour, r.status \
          ORDER BY r.bucket_hour",
    )
    .bind(params.project_id)
    .bind(params.bucket_source.as_str())
    .bind(from)
    .bind(params.to)
    .bind(params.service_id)
    .fetch_all(&state.db)
    .await?;

    let buckets = rows
        .into_iter()
        .map(|(bucket_hour, status, event_count)| RollupBucket {
            bucket_hour,
            status,
            event_count,
        })
        .collect();

    Ok(Json(AnalyticsResponse {
        buckets,
        from,
        to: params.to,
        bucket_source: params.bucket_source.as_str(),
    }))
}
