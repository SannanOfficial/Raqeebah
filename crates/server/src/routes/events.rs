use crate::ServerState;
use crate::auth::AuthenticatedService;
use crate::chain::{self, IncomingEvent};
use crate::error::{ApiError, ApiResult};
use axum::Json;
use axum::extract::State;
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_BATCH_SIZE: usize = 1000;
const MAX_MESSAGE_BYTES: usize = 1024 * 1024;
const MAX_TIMESTAMP_FUTURE_HOURS: i64 = 24;
const MAX_TIMESTAMP_PAST_DAYS: i64 = 90;
const DRIFT_WARNING_SECONDS: i64 = 3600;

#[derive(Deserialize)]
pub struct EventRequest {
    pub idempotency_key: String,
    pub run_id: String,
    pub status: String,
    #[serde(default)]
    pub message: Option<String>,
    #[serde(default)]
    pub metadata: Option<Value>,
    pub timestamp: DateTime<Utc>,
}

#[derive(Deserialize)]
pub struct BatchRequest {
    pub events: Vec<EventRequest>,
}

#[derive(Serialize)]
pub struct EventResponse {
    pub sequence_number: i64,
    pub chain_hash: String,
    pub inserted: bool,
}

#[derive(Serialize)]
pub struct BatchResponse {
    pub results: Vec<EventResponse>,
    pub inserted: usize,
    pub duplicates: usize,
}

const VALID_STATUSES: [&str; 4] = ["init", "success", "failure", "log"];

fn validate(event: &EventRequest) -> ApiResult<()> {
    if !VALID_STATUSES.contains(&event.status.as_str()) {
        return Err(ApiError::BadRequest(format!(
            "status must be one of {}",
            VALID_STATUSES.join(", ")
        )));
    }

    if event.idempotency_key.trim().is_empty() {
        return Err(ApiError::BadRequest("idempotency_key is required".into()));
    }

    if event.run_id.trim().is_empty() {
        return Err(ApiError::BadRequest("run_id is required".into()));
    }

    if let Some(message) = &event.message {
        if message.len() > MAX_MESSAGE_BYTES {
            return Err(ApiError::BadRequest(format!(
                "message exceeds {MAX_MESSAGE_BYTES} bytes"
            )));
        }
    }

    let now = Utc::now();

    if event.timestamp > now + TimeDelta::hours(MAX_TIMESTAMP_FUTURE_HOURS) {
        return Err(ApiError::BadRequest(format!(
            "timestamp is more than {MAX_TIMESTAMP_FUTURE_HOURS} hours in the future"
        )));
    }

    if event.timestamp < now - TimeDelta::days(MAX_TIMESTAMP_PAST_DAYS) {
        return Err(ApiError::BadRequest(format!(
            "timestamp is more than {MAX_TIMESTAMP_PAST_DAYS} days in the past"
        )));
    }

    let drift = (now - event.timestamp).num_seconds().abs();
    if drift > DRIFT_WARNING_SECONDS {
        tracing::warn!(
            drift_seconds = drift,
            run_id = %event.run_id,
            "sender timestamp differs substantially from receipt time; check the client's clock"
        );
    }

    Ok(())
}

impl EventRequest {
    fn into_incoming(self) -> IncomingEvent {
        IncomingEvent {
            idempotency_key: self.idempotency_key,
            run_id: self.run_id,
            status: self.status,
            message: self.message,
            metadata: self
                .metadata
                .unwrap_or_else(|| Value::Object(Default::default())),
            timestamp: self.timestamp,
        }
    }
}

async fn ingest(
    state: &ServerState,
    service_id: uuid::Uuid,
    events: Vec<IncomingEvent>,
) -> ApiResult<Vec<EventResponse>> {
    let mut tx = state.db.begin().await?;
    let outcomes = chain::write_events(&mut tx, service_id, &events).await?;
    tx.commit().await?;

    if let Some(head) = outcomes.iter().rev().find(|o| o.inserted) {
        state.signer_worker.notify(service_id, head.sequence_number);
    }

    Ok(outcomes
        .into_iter()
        .map(|o| EventResponse {
            sequence_number: o.sequence_number,
            chain_hash: o.chain_hash,
            inserted: o.inserted,
        })
        .collect())
}

pub async fn create(
    State(state): State<ServerState>,
    auth: AuthenticatedService<EventRequest>,
) -> ApiResult<Json<EventResponse>> {
    validate(&auth.payload)?;
    let results = ingest(&state, auth.service_id, vec![auth.payload.into_incoming()]).await?;
    Ok(Json(
        results.into_iter().next().expect("one event in, one out"),
    ))
}

pub async fn create_batch(
    State(state): State<ServerState>,
    auth: AuthenticatedService<BatchRequest>,
) -> ApiResult<Json<BatchResponse>> {
    let events = auth.payload.events;

    if events.is_empty() {
        return Err(ApiError::BadRequest("events must not be empty".into()));
    }

    if events.len() > MAX_BATCH_SIZE {
        return Err(ApiError::BadRequest(format!(
            "batch exceeds {MAX_BATCH_SIZE} events"
        )));
    }

    for event in &events {
        validate(event)?;
    }

    let incoming: Vec<IncomingEvent> = events.into_iter().map(|e| e.into_incoming()).collect();
    let results = ingest(&state, auth.service_id, incoming).await?;

    let inserted = results.iter().filter(|r| r.inserted).count();
    let duplicates = results.len() - inserted;

    Ok(Json(BatchResponse {
        results,
        inserted,
        duplicates,
    }))
}
