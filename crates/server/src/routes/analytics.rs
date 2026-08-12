use crate::ServerState;
use crate::auth::Authenticated;
use crate::error::{ApiError, ApiResult};
use crate::routes::query::authorise_project;
use axum::Json;
use axum::extract::State;
use axum_extra::extract::Query;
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
    #[serde(default)]
    pub service_id: Vec<Uuid>,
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
pub struct ReceiptLag {
    pub event_count: i64,
    pub mean_ms: Option<i64>,
    pub min_ms: Option<i64>,
    pub max_ms: Option<i64>,
}

#[derive(Serialize)]
pub struct ServiceLag {
    pub service_id: Uuid,
    pub process_name: String,
    pub event_count: i64,
    pub mean_ms: Option<i64>,
    pub max_ms: Option<i64>,
}

#[derive(Serialize)]
pub struct AnalyticsResponse {
    pub buckets: Vec<RollupBucket>,
    pub lag: ReceiptLag,
    pub service_lag: Vec<ServiceLag>,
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

    let source = params.bucket_source.as_str();
    let services: Option<Vec<Uuid>> =
        (!params.service_id.is_empty()).then(|| params.service_id.clone());

    let rows: Vec<(DateTime<Utc>, String, i64)> = sqlx::query_as(
        "SELECT r.bucket_hour, r.status, sum(r.event_count)::bigint AS event_count \
           FROM event_rollups r \
           JOIN services s ON s.id = r.service_id \
          WHERE s.project_id = $1 \
            AND r.bucket_source = $2 \
            AND r.bucket_hour >= $3 \
            AND ($4::timestamptz IS NULL OR r.bucket_hour <= $4) \
            AND ($5::uuid[] IS NULL OR r.service_id = ANY($5)) \
          GROUP BY r.bucket_hour, r.status \
          ORDER BY r.bucket_hour",
    )
    .bind(params.project_id)
    .bind(source)
    .bind(from)
    .bind(params.to)
    .bind(&services)
    .fetch_all(&state.db)
    .await?;

    let lag: (Option<i64>, Option<f64>, Option<i64>, Option<i64>) = sqlx::query_as(
        "SELECT sum(r.event_count)::bigint, \
                sum(r.lag_ms_sum)::float8 / nullif(sum(r.event_count), 0), \
                min(r.lag_ms_min), \
                max(r.lag_ms_max) \
           FROM event_rollups r \
           JOIN services s ON s.id = r.service_id \
          WHERE s.project_id = $1 \
            AND r.bucket_source = $2 \
            AND r.bucket_hour >= $3 \
            AND ($4::timestamptz IS NULL OR r.bucket_hour <= $4) \
            AND ($5::uuid[] IS NULL OR r.service_id = ANY($5))",
    )
    .bind(params.project_id)
    .bind(source)
    .bind(from)
    .bind(params.to)
    .bind(&services)
    .fetch_one(&state.db)
    .await?;

    let service_rows: Vec<(Uuid, String, i64, Option<f64>, Option<i64>)> = sqlx::query_as(
        "SELECT r.service_id, s.process_name, sum(r.event_count)::bigint, \
                sum(r.lag_ms_sum)::float8 / nullif(sum(r.event_count), 0), \
                max(r.lag_ms_max) \
           FROM event_rollups r \
           JOIN services s ON s.id = r.service_id \
          WHERE s.project_id = $1 \
            AND r.bucket_source = $2 \
            AND r.bucket_hour >= $3 \
            AND ($4::timestamptz IS NULL OR r.bucket_hour <= $4) \
            AND ($5::uuid[] IS NULL OR r.service_id = ANY($5)) \
          GROUP BY r.service_id, s.process_name \
          ORDER BY max(abs(r.lag_ms_max)) DESC NULLS LAST",
    )
    .bind(params.project_id)
    .bind(source)
    .bind(from)
    .bind(params.to)
    .bind(&services)
    .fetch_all(&state.db)
    .await?;

    Ok(Json(AnalyticsResponse {
        buckets: rows
            .into_iter()
            .map(|(bucket_hour, status, event_count)| RollupBucket {
                bucket_hour,
                status,
                event_count,
            })
            .collect(),
        lag: ReceiptLag {
            event_count: lag.0.unwrap_or(0),
            mean_ms: lag.1.map(|m| m.round() as i64),
            min_ms: lag.2,
            max_ms: lag.3,
        },
        service_lag: service_rows
            .into_iter()
            .map(
                |(service_id, process_name, event_count, mean, max_ms)| ServiceLag {
                    service_id,
                    process_name,
                    event_count,
                    mean_ms: mean.map(|m| m.round() as i64),
                    max_ms,
                },
            )
            .collect(),
        from,
        to: params.to,
        bucket_source: source,
    }))
}
