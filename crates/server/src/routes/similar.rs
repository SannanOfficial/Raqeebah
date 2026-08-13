use crate::ServerState;
use crate::auth::Authenticated;
use crate::error::{ApiError, ApiResult};
use crate::routes::query::{EventRecord, authorise_project};
use crate::users::{Action, require};
use axum::Json;
use axum::extract::State;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

const DEFAULT_LIMIT: i64 = 25;
const MAX_LIMIT: i64 = 100;
const MIN_TEXT_LENGTH: usize = 3;

#[derive(Deserialize)]
pub struct SimilarRequest {
    pub project_id: Uuid,
    /// Find events like this one, using its stored vector. No model call.
    pub like_event_id: Option<Uuid>,
    /// Find events like this text, which has to be embedded first.
    pub text: Option<String>,
    #[serde(default)]
    pub service_id: Vec<Uuid>,
    pub limit: Option<i64>,
}

#[derive(Serialize)]
pub struct Match {
    #[serde(flatten)]
    pub event: EventRecord,
    /// Cosine distance: 0 is identical, 2 is opposite.
    ///
    /// Deliberately a distance rather than a percentage. There is no honest way
    /// to turn this into a confidence, and naming it a score would invite one.
    pub distance: f32,
}

#[derive(Serialize)]
pub struct SimilarResponse {
    pub matches: Vec<Match>,
    /// What was actually searched, and what was not.
    ///
    /// `eligible` counts events in scope that carry a message and were recorded
    /// at or after the feature was enabled — the set coverage is guaranteed
    /// over. Counting against *every* event instead, as this used to, buried a
    /// genuine gap in the events that pre-date the feature and were never
    /// eligible, so a healthy server and a broken one looked identical.
    pub eligible: i64,
    pub embedded: i64,
    /// Queued but not embedded yet. Coverage is eventual, and this is the lag.
    pub pending: i64,
    /// Set aside after repeated failures. Genuinely not searchable, and named
    /// rather than hidden.
    pub quarantined: i64,
}

pub async fn find_similar(
    State(state): State<ServerState>,
    Authenticated(user): Authenticated,
    Json(body): Json<SimilarRequest>,
) -> ApiResult<Json<SimilarResponse>> {
    require(user.role, Action::ViewEvents)?;

    // Before validating the input, matching how `contains` gates on trigram:
    // a server without the feature should say so rather than complain about
    // arguments to something it cannot do at all.
    let Some(embedding) = state.embedding.clone() else {
        return Err(ApiError::FeatureUnavailable {
            feature: "semantic search",
            reason: "pgvector is not installed or similarity search is not enabled",
        });
    };

    authorise_project(&state, &user, body.project_id).await?;

    let limit = body.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);

    let target = match (body.like_event_id, body.text.as_deref()) {
        (Some(_), Some(_)) => {
            return Err(ApiError::BadRequest(
                "give either like_event_id or text, not both".into(),
            ));
        }
        (None, None) => {
            return Err(ApiError::BadRequest(
                "one of like_event_id or text is required".into(),
            ));
        }
        (Some(event_id), None) => stored_vector(&state, body.project_id, event_id).await?,
        (None, Some(text)) => embed_query(&embedding, text).await?,
    };

    let coverage = coverage(&state, &embedding, body.project_id, &body.service_id).await?;

    let mut query = sqlx::QueryBuilder::new(
        "SELECT e.id, e.service_id, e.run_id, e.sequence_number, e.status, \
                e.message, e.line_count, e.metadata, e.timestamp, e.created_at, \
                (e.content_salt IS NULL) AS tombstoned, \
                (ee.embedding <=> ",
    );
    query.push_bind(target.clone());
    query.push(
        "::vector) AS distance \
           FROM event_embeddings ee \
           JOIN events e ON e.id = ee.event_id AND e.timestamp = ee.event_ts \
           JOIN services s ON s.id = e.service_id \
          WHERE s.project_id = ",
    );
    query.push_bind(body.project_id);

    if !body.service_id.is_empty() {
        query.push(" AND e.service_id = ANY(");
        query.push_bind(body.service_id.clone());
        query.push("::uuid[])");
    }

    // The seed is always its own nearest neighbour, which tells the reader
    // nothing they did not already know.
    if let Some(event_id) = body.like_event_id {
        query.push(" AND e.id <> ");
        query.push_bind(event_id);
    }

    query.push(" ORDER BY ee.embedding <=> ");
    query.push_bind(target);
    query.push("::vector LIMIT ");
    query.push_bind(limit);

    let rows = query
        .build_query_as::<(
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
            f64,
        )>()
        .fetch_all(&state.db)
        .await?;

    let matches = rows
        .into_iter()
        .map(|row| Match {
            event: EventRecord {
                id: row.0,
                service_id: row.1,
                run_id: row.2,
                sequence_number: row.3,
                status: row.4,
                message: row.5,
                line_count: row.6,
                metadata: row.7,
                timestamp: row.8,
                created_at: row.9,
                tombstoned: row.10,
            },
            distance: row.11 as f32,
        })
        .collect();

    Ok(Json(SimilarResponse {
        matches,
        eligible: coverage.eligible,
        embedded: coverage.embedded,
        pending: coverage.pending,
        quarantined: coverage.quarantined,
    }))
}

/// The seed event's own vector.
///
/// Scoped to the project deliberately: without it, this endpoint would answer
/// "does this event id exist" for any id in the deployment, which is exactly
/// the cross-tenant leak the 404-for-everything rule exists to prevent.
async fn stored_vector(state: &ServerState, project_id: Uuid, event_id: Uuid) -> ApiResult<String> {
    let row: Option<(String,)> = sqlx::query_as(
        "SELECT ee.embedding::text \
           FROM event_embeddings ee \
           JOIN events e ON e.id = ee.event_id AND e.timestamp = ee.event_ts \
           JOIN services s ON s.id = e.service_id \
          WHERE ee.event_id = $1 AND s.project_id = $2",
    )
    .bind(event_id)
    .bind(project_id)
    .fetch_optional(&state.db)
    .await?;

    // A tombstoned event has no embedding, and neither does one the worker has
    // not reached. Both are "nothing to compare against" rather than an error
    // about the event itself.
    row.map(|(vector,)| vector)
        .ok_or(ApiError::NotFound("embedding for this event"))
}

async fn embed_query(
    embedding: &crate::embed_worker::EmbeddingRuntime,
    text: &str,
) -> ApiResult<String> {
    let trimmed = text.trim();
    if trimmed.len() < MIN_TEXT_LENGTH {
        return Err(ApiError::BadRequest(format!(
            "text must be at least {MIN_TEXT_LENGTH} characters"
        )));
    }

    let embedder = embedding.embedder.clone();
    let owned = vec![trimmed.to_string()];
    let vectors = tokio::task::spawn_blocking(move || embedder.embed(&owned))
        .await
        .map_err(|e| ApiError::Internal(anyhow::anyhow!("embedding failed: {e}")))?;

    let vector = vectors
        .into_iter()
        .next()
        .ok_or_else(|| ApiError::Internal(anyhow::anyhow!("the embedder returned nothing")))?;

    // Text with no in-vocabulary tokens pools to a zero vector — Model2Vec is a
    // lookup and a pool, with no forward pass to fall back on. Cosine distance
    // divides by the norm, so pgvector answers NULL for every row rather than
    // raising, and those nulls travel the whole way to the client. This first
    // surfaced as a crash in the dashboard rather than an error here.
    //
    // Rejected before the query is built, since this is the only place with
    // enough context to tell the reader what actually went wrong.
    if vector.iter().all(|v| *v == 0.0) {
        return Err(ApiError::BadRequest(
            "none of that text is in the model's vocabulary, so there is nothing \
             to compare against"
                .into(),
        ));
    }

    crate::embed_worker::to_vector_literal(&vector).ok_or_else(|| {
        ApiError::Internal(anyhow::anyhow!("the embedder produced no usable vector"))
    })
}

struct Coverage {
    eligible: i64,
    embedded: i64,
    pending: i64,
    quarantined: i64,
}

/// How much of the scope is actually searchable, and what is missing.
///
/// Scoped to events at or after `enabled_at`, because those are the ones
/// coverage is guaranteed over — there is no backfill, and counting the rest
/// would make a permanent, expected shortfall look like a fault (and hide a
/// real one inside it).
async fn coverage(
    state: &ServerState,
    embedding: &crate::embed_worker::EmbeddingRuntime,
    project_id: Uuid,
    service_ids: &[Uuid],
) -> ApiResult<Coverage> {
    let mut query = sqlx::QueryBuilder::new(
        "SELECT count(*) FILTER (WHERE e.message IS NOT NULL), \
                count(ee.event_id), \
                count(q.event_id) FILTER (WHERE q.quarantined_at IS NULL), \
                count(q.event_id) FILTER (WHERE q.quarantined_at IS NOT NULL) \
           FROM events e \
           JOIN services s ON s.id = e.service_id \
           LEFT JOIN event_embeddings ee \
             ON ee.event_id = e.id AND ee.event_ts = e.timestamp \
           LEFT JOIN embedding_queue q \
             ON q.event_id = e.id AND q.event_ts = e.timestamp \
          WHERE s.project_id = ",
    );
    query.push_bind(project_id);
    query.push(" AND e.created_at >= ");
    query.push_bind(embedding.enabled_at);

    if !service_ids.is_empty() {
        query.push(" AND e.service_id = ANY(");
        query.push_bind(service_ids.to_vec());
        query.push("::uuid[])");
    }

    let (eligible, embedded, pending, quarantined): (i64, i64, i64, i64) =
        query.build_query_as().fetch_one(&state.db).await?;

    Ok(Coverage {
        eligible,
        embedded,
        pending,
        quarantined,
    })
}

/// What this server can do, so the dashboard can offer only what works.
///
/// Without this the only way to discover that similarity search is unavailable
/// is to try it and read a 501, which means offering a control that fails.
pub async fn capabilities(
    State(state): State<ServerState>,
    Authenticated(_user): Authenticated,
) -> ApiResult<Json<crate::capabilities::Capabilities>> {
    Ok(Json(state.capabilities))
}
