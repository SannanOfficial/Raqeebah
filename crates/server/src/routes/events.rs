use crate::ServerState;
use crate::auth::AuthenticatedService;
use crate::chain::{self, IncomingEvent};
use crate::error::{ApiError, ApiResult};
use crate::live::{self, Notice, NoticeBody};
use crate::routes::query::EventRecord;
use axum::Json;
use axum::extract::State;
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Public so `environment` can refuse a burst that could never admit a full
/// batch — a limit configured below this would reject maximal batches forever.
pub const MAX_BATCH_SIZE: usize = 1000;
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

const VALID_STATUSES: [&str; 5] = ["init", "success", "failure", "finished", "log"];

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

/// Admission control, run after the request is known to be well-formed and
/// before the transaction opens.
///
/// `/services/whoami` deliberately has no budget: it is a single indexed
/// `SELECT`, reachable only with a valid signature, and it writes nothing.
fn admit(
    state: &ServerState,
    service_id: uuid::Uuid,
    events: usize,
) -> ApiResult<crate::ratelimit::IngestPermit> {
    state
        .limits
        .admit(service_id, events)
        .map_err(|refusal| ApiError::rate_limited(refusal.retry_after()))
}

async fn ingest(
    state: &ServerState,
    service_id: uuid::Uuid,
    project_id: uuid::Uuid,
    events: Vec<IncomingEvent>,
) -> ApiResult<Vec<EventResponse>> {
    let mut tx = state.db.begin().await?;
    let outcomes =
        chain::write_events(&mut tx, service_id, &events, state.embedding.is_some()).await?;
    tx.commit().await?;

    if let Some(head) = outcomes.iter().rev().find(|o| o.inserted) {
        state.signer_worker.notify(service_id, head.sequence_number);
    }

    // Skipped entirely when nobody is watching, which is the ordinary case.
    // The saving is building the records, not the send.
    let records = if state.live.is_watched() {
        build_records(service_id, events, &outcomes)
    } else {
        Vec::new()
    };

    if !records.is_empty() {
        publish(state, project_id, service_id, records);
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

fn build_records(
    service_id: uuid::Uuid,
    events: Vec<IncomingEvent>,
    outcomes: &[chain::WriteOutcome],
) -> Vec<EventRecord> {
    events
        .into_iter()
        .zip(outcomes)
        .filter_map(|(event, outcome)| {
            let (id, created_at) = outcome.id.zip(outcome.created_at)?;
            Some(EventRecord {
                id,
                service_id,
                line_count: chain::line_count(event.message.as_deref()),
                run_id: event.run_id,
                sequence_number: outcome.sequence_number,
                status: event.status,
                message: event.message,
                metadata: event.metadata,
                timestamp: event.timestamp,
                created_at,
                tombstoned: false,
            })
        })
        .collect()
}

/// One notice per ingest call.
///
/// Publishing per event would evict the whole ring on a large batch and hand
/// every subscriber a lag, and would cost the client one state update per
/// line rather than per request.
fn publish(
    state: &ServerState,
    project_id: uuid::Uuid,
    service_id: uuid::Uuid,
    records: Vec<EventRecord>,
) {
    // A genuinely-inserted `init` is exactly-once per run, enforced by
    // `one_lifecycle_event_per_run`. A run that never sends one is still
    // announced by its events; this only enriches.
    for record in records.iter().filter(|r| r.status == "init") {
        state.live.publish(Notice {
            project_id,
            service_id,
            body: NoticeBody::RunStarted {
                run_id: record.run_id.clone(),
                started_at: record.timestamp,
            },
        });
    }

    state.live.publish(Notice {
        project_id,
        service_id,
        body: live::events_body(records),
    });
}

pub async fn create(
    State(state): State<ServerState>,
    auth: AuthenticatedService<EventRequest>,
) -> ApiResult<Json<EventResponse>> {
    validate(&auth.payload)?;

    // A real binding, not `let _`, which would drop the seat immediately. This
    // one lives to the end of the body and so is released on every exit path,
    // including the `?` below and a client that disconnects mid-request.
    let _permit = admit(&state, auth.service_id, 1)?;

    let results = ingest(
        &state,
        auth.service_id,
        auth.project_id,
        vec![auth.payload.into_incoming()],
    )
    .await?;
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

    // Charged after validation and after the size checks above, for three
    // reasons: `events.len()` is then known to be within `MAX_BATCH_SIZE`, a
    // malformed batch costs a service none of its budget, and a batch the
    // server was going to reject anyway never draws the bucket down.
    let _permit = admit(&state, auth.service_id, events.len())?;

    let incoming: Vec<IncomingEvent> = events.into_iter().map(|e| e.into_incoming()).collect();
    let results = ingest(&state, auth.service_id, auth.project_id, incoming).await?;

    let inserted = results.iter().filter(|r| r.inserted).count();
    let duplicates = results.len() - inserted;

    Ok(Json(BatchResponse {
        results,
        inserted,
        duplicates,
    }))
}
