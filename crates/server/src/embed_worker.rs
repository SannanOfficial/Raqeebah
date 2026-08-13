use crate::embedder::Embedder;
use crate::shutdown::Shutdown;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

/// How many events are embedded per pass.
const BATCH: i64 = 256;

/// A ceiling on the *text* in one pass, which `BATCH` alone does not give.
///
/// A message may be a megabyte (`routes::events::MAX_MESSAGE_BYTES`), so 256
/// rows can be 256 MB of text. Claiming by row count alone lets an ordinary
/// verbose sender walk the worker into the OOM killer.
const BATCH_BYTES: usize = 8 * 1024 * 1024;

/// How long to wait after finding nothing. A full batch skips the wait, so a
/// backlog drains at full speed and an idle server costs one query a second.
const IDLE_INTERVAL: Duration = Duration::from_secs(1);

/// How long a claim is good for. A worker killed mid-embed leaves rows claimed;
/// after this they are claimable again, which is what makes a crash cost a
/// repeat rather than a gap.
const CLAIM_LEASE: Duration = Duration::from_secs(300);

/// How many times an item may be attempted before it is set aside.
///
/// The count is incremented when a row is *claimed*, not when it fails, and
/// that ordering is the whole point: a row that kills the process — an OOM, a
/// panic in the model — never reaches a failure handler, so a counter
/// incremented on failure would sit at zero forever while the same row crashed
/// the worker on every restart.
const MAX_ATTEMPTS: i32 = 5;

/// Reported when the queue is this deep, so a server that cannot keep up says
/// so rather than quietly falling further behind.
const LAG_WARNING: i64 = 10_000;

/// Everything similarity search needs, present only when *all* of it is.
///
/// This is deliberately one value rather than a `Capabilities.vector` boolean
/// beside an `Option<Embedder>`. Those are two gates over the same feature and
/// they can disagree — pgvector missing while the model loads fine, say —
/// which produces either a worker looping on a table that does not exist or an
/// enqueue with nothing draining it.
#[derive(Clone)]
pub struct EmbeddingRuntime {
    pub embedder: Arc<Embedder>,
    /// When the feature was first switched on. Coverage is complete from here;
    /// events older than this were never eligible and are not backfilled.
    pub enabled_at: DateTime<Utc>,
}

/// A claimed item on its way to being embedded.
struct Claimed {
    event_id: Uuid,
    event_ts: DateTime<Utc>,
    /// `None` once the event has been tombstoned, or if it no longer exists.
    /// Either way there is nothing to embed and the queue row is dropped.
    message: Option<String>,
}

/// Prepares the database and proves every precondition, or refuses.
///
/// Returns `Err` rather than a disabled feature for conditions that mean the
/// deployment is *inconsistent* — as opposed to simply not having pgvector,
/// which is a legitimate configuration and turns the feature off upstream of
/// this.
pub async fn setup(pg: &PgPool, embedder: Arc<Embedder>) -> Result<EmbeddingRuntime, String> {
    ensure_queue_table(pg)
        .await
        .map_err(|e| format!("could not create embedding_queue: {e}"))?;

    verify_tombstone_erases_the_queue(pg).await?;

    let enabled_at = ensure_epoch(pg)
        .await
        .map_err(|e| format!("could not record the embedding epoch: {e}"))?;

    tracing::info!(
        dimensions = embedder.dimensions(),
        %enabled_at,
        "embedding runtime ready"
    );

    Ok(EmbeddingRuntime {
        embedder,
        enabled_at,
    })
}

/// Refuses to run if the deployed `tombstone_event` predates the queue.
///
/// The server deliberately does not run its own migrations, so a binary can be
/// upgraded without the schema. If that happens here the consequence is not a
/// missing feature but a **privacy hole**: redaction would no longer stop an
/// event that is sitting in the queue from being embedded moments later, and
/// an embedding of destroyed text is exactly what the content salt exists to
/// prevent. Refusing is the only safe answer, and it follows the convention
/// `check_embedding_dimensions` already set.
async fn verify_tombstone_erases_the_queue(pg: &PgPool) -> Result<(), String> {
    // Resolved through `search_path`, not by name across the whole catalogue.
    // A bare `WHERE proname = …` matches every schema in the database — the
    // test schemas each hold their own copy — so it could read a function this
    // connection will never call and pass a check that should have failed.
    let source: Option<(String,)> =
        sqlx::query_as("SELECT prosrc FROM pg_proc WHERE oid = to_regproc('tombstone_event')")
            .fetch_optional(pg)
            .await
            .map_err(|e| format!("could not read tombstone_event: {e}"))?;

    let Some((source,)) = source else {
        return Err(
            "tombstone_event is missing from this database; apply the schema \
                    from crates/server/migrations/ before enabling similarity search"
                .into(),
        );
    };

    if !source.contains("embedding_queue") {
        return Err(
            "the tombstone_event in this database does not erase embedding_queue, \
                    so a redacted event could still be embedded from the queue moments \
                    later. Apply the outstanding migrations in crates/server/migrations/ \
                    before enabling similarity search."
                .into(),
        );
    }

    Ok(())
}

/// Starts the worker and supervises it.
///
/// The task returned here does not embed anything itself; it restarts the loop
/// if the loop dies. Previously a panic inside the model ended the worker
/// outright, and because nothing polls its handle until shutdown, the server
/// went on accepting events and embedding none of them, with no log line —
/// total, silent and permanent until someone restarted the process.
pub fn spawn(
    pg: PgPool,
    runtime: EmbeddingRuntime,
    shutdown: Shutdown,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut backoff = Duration::from_secs(1);

        loop {
            let attempt = tokio::spawn(run(pg.clone(), runtime.clone(), shutdown.clone()));

            match attempt.await {
                Ok(()) if shutdown.is_shutting_down() => break,
                Ok(()) => tracing::error!("embedding worker exited without a shutdown signal"),
                Err(e) if e.is_panic() => tracing::error!("embedding worker panicked: {e}"),
                Err(_) => break,
            }

            if shutdown.is_shutting_down() {
                break;
            }

            tracing::error!(
                restarting_in_secs = backoff.as_secs(),
                "restarting the embedding worker"
            );

            tokio::select! {
                _ = tokio::time::sleep(backoff) => {}
                _ = shutdown.wait() => break,
            }

            backoff = (backoff * 2).min(Duration::from_secs(60));
        }

        tracing::info!("embedding worker stopped");
    })
}

async fn run(pg: PgPool, runtime: EmbeddingRuntime, shutdown: Shutdown) {
    tracing::info!("embedding worker started");

    loop {
        let embedded = match pass(&pg, &runtime).await {
            Ok(n) => n,
            Err(e) => {
                // Nothing was dequeued, so the same rows are retried. The
                // attempt counter was already committed at claim time, so a
                // row that fails repeatedly still reaches quarantine.
                tracing::error!(error = %e, "embedding pass failed; retrying");
                0
            }
        };

        if embedded == BATCH as usize {
            if shutdown.is_shutting_down() {
                break;
            }
            continue;
        }

        tokio::select! {
            _ = tokio::time::sleep(IDLE_INTERVAL) => {}
            _ = shutdown.wait() => break,
        }
    }
}

/// One batch: quarantine, claim, embed, store.
///
/// No transaction is held across the embed call. Holding one would pin a
/// connection out of a pool of ten for the whole CPU-bound stretch, sit idle in
/// transaction (which a standard `idle_in_transaction_session_timeout` would
/// then kill mid-flight), hold back the vacuum horizon, and block
/// `CREATE INDEX CONCURRENTLY` during partition maintenance.
async fn pass(pg: &PgPool, runtime: &EmbeddingRuntime) -> Result<usize, sqlx::Error> {
    quarantine_exhausted(pg).await?;

    let claimed = claim(pg).await?;
    if claimed.is_empty() {
        return Ok(0);
    }

    // Tombstoned between enqueue and claim, or the event is gone. Nothing to
    // embed, and the queue row must not linger.
    let (embeddable, discard): (Vec<Claimed>, Vec<Claimed>) =
        claimed.into_iter().partition(|c| c.message.is_some());

    if !discard.is_empty() {
        drop_from_queue(pg, &discard).await?;
    }

    if embeddable.is_empty() {
        return Ok(0);
    }

    let texts: Vec<String> = embeddable
        .iter()
        .map(|c| c.message.clone().unwrap_or_default())
        .collect();

    let embedder = Arc::clone(&runtime.embedder);
    let expected = texts.len();
    let vectors = match tokio::task::spawn_blocking(move || embedder.embed(&texts)).await {
        Ok(vectors) => vectors,
        Err(e) => {
            // A panic in the model is one bad input, not the end of the worker.
            // The rows stay claimed, the lease returns them, and their attempt
            // counts climb until they are quarantined individually.
            tracing::error!(error = %e, rows = expected, "the embedder failed on this batch");
            return Ok(0);
        }
    };

    // An unasserted cross-crate invariant sitting directly on the coverage
    // guarantee. A short return would silently drop the tail of the batch.
    if vectors.len() != expected {
        tracing::error!(
            expected,
            produced = vectors.len(),
            "the embedder returned the wrong number of vectors; batch abandoned"
        );
        return Ok(0);
    }

    let mut ids = Vec::with_capacity(expected);
    let mut stamps = Vec::with_capacity(expected);
    let mut literals = Vec::with_capacity(expected);

    for (item, vector) in embeddable.iter().zip(&vectors) {
        match to_vector_literal(vector) {
            Some(literal) => {
                ids.push(item.event_id);
                stamps.push(item.event_ts);
                literals.push(literal);
            }
            None => {
                // Either the model produced inf or NaN, which pgvector refuses
                // outright, or it produced a zero vector, which pgvector stores
                // and then answers NULL for on every comparison. Both would
                // otherwise recur on every retry — the first aborting the whole
                // batch's insert, the second silently poisoning results — so
                // the row is set aside instead.
                tracing::error!(
                    event_id = %item.event_id,
                    "the embedder produced an unusable vector; quarantining"
                );
                quarantine_one(pg, item, "the model produced an unusable vector").await?;
            }
        }
    }

    if ids.is_empty() {
        return Ok(0);
    }

    let stored = store(pg, &ids, &stamps, &literals).await?;
    report_lag(pg).await;

    Ok(stored)
}

/// Removes the queue rows and writes their vectors in one statement.
///
/// The insert is driven by the delete's `RETURNING`, so a row that somebody
/// else already removed cannot produce a vector. That is what closes the
/// redaction race: `tombstone_event` deletes the queue row *before* it deletes
/// the embedding, so it either blocks here until this statement commits — and
/// then removes the vector this wrote — or wins the row and leaves nothing for
/// this to write. There is no ordering in which an embedding of a destroyed
/// message survives.
async fn store(
    pg: &PgPool,
    ids: &[Uuid],
    stamps: &[DateTime<Utc>],
    literals: &[String],
) -> Result<usize, sqlx::Error> {
    let result = sqlx::query(
        "WITH removed AS ( \
             DELETE FROM embedding_queue q \
              WHERE (q.event_id, q.event_ts) \
                    IN (SELECT * FROM unnest($1::uuid[], $2::timestamptz[])) \
             RETURNING q.event_id, q.event_ts \
         ) \
         INSERT INTO event_embeddings (event_id, event_ts, embedding) \
         SELECT r.event_id, r.event_ts, v.vec::vector \
           FROM removed r \
           JOIN unnest($1::uuid[], $2::timestamptz[], $3::text[]) AS v(id, ts, vec) \
             ON v.id = r.event_id AND v.ts = r.event_ts \
           JOIN events e ON e.id = r.event_id AND e.timestamp = r.event_ts \
          WHERE e.message IS NOT NULL \
         ON CONFLICT (event_id, event_ts) DO NOTHING",
    )
    .bind(ids)
    .bind(stamps)
    .bind(literals)
    .execute(pg)
    .await?;

    Ok(result.rows_affected() as usize)
}

/// Takes a batch, marking it claimed and counting the attempt before any work.
async fn claim(pg: &PgPool) -> Result<Vec<Claimed>, sqlx::Error> {
    let lease = chrono::Duration::from_std(CLAIM_LEASE).unwrap_or(chrono::Duration::seconds(300));

    let rows: Vec<(Uuid, DateTime<Utc>, Option<String>)> = sqlx::query_as(
        "WITH picked AS ( \
             SELECT q.event_id, q.event_ts FROM embedding_queue q \
              WHERE q.quarantined_at IS NULL \
                AND (q.claimed_at IS NULL OR q.claimed_at < now() - $2::interval) \
              ORDER BY q.enqueued_at, q.event_id \
              LIMIT $1 \
              FOR UPDATE SKIP LOCKED \
         ), bumped AS ( \
             UPDATE embedding_queue q \
                SET claimed_at = now(), attempts = q.attempts + 1 \
               FROM picked p \
              WHERE q.event_id = p.event_id AND q.event_ts = p.event_ts \
             RETURNING q.event_id, q.event_ts \
         ) \
         SELECT b.event_id, b.event_ts, e.message \
           FROM bumped b \
           LEFT JOIN events e ON e.id = b.event_id AND e.timestamp = b.event_ts",
    )
    .bind(BATCH)
    .bind(lease)
    .fetch_all(pg)
    .await?;

    // Bounded by text as well as rows. Anything trimmed here keeps its claim
    // and is picked up by the next pass once the lease lapses, so nothing is
    // dropped — only deferred.
    let mut budget = BATCH_BYTES;
    let mut claimed = Vec::with_capacity(rows.len());

    for (event_id, event_ts, message) in rows {
        let cost = message.as_ref().map(|m| m.len()).unwrap_or(0);
        if cost > budget && !claimed.is_empty() {
            break;
        }
        budget = budget.saturating_sub(cost);
        claimed.push(Claimed {
            event_id,
            event_ts,
            message,
        });
    }

    Ok(claimed)
}

async fn drop_from_queue(pg: &PgPool, items: &[Claimed]) -> Result<(), sqlx::Error> {
    let ids: Vec<Uuid> = items.iter().map(|c| c.event_id).collect();
    let stamps: Vec<DateTime<Utc>> = items.iter().map(|c| c.event_ts).collect();

    sqlx::query(
        "DELETE FROM embedding_queue \
          WHERE (event_id, event_ts) IN (SELECT * FROM unnest($1::uuid[], $2::timestamptz[]))",
    )
    .bind(&ids)
    .bind(&stamps)
    .execute(pg)
    .await?;

    Ok(())
}

/// Sets aside anything that has been tried too often.
///
/// Run before the claim rather than after a failure, so a row that takes the
/// process down with it is still counted out. Without this a single poison
/// input sits at the head of the queue forever and nothing behind it is ever
/// embedded — a durable queue that guarantees nothing.
async fn quarantine_exhausted(pg: &PgPool) -> Result<(), sqlx::Error> {
    let result = sqlx::query(
        "UPDATE embedding_queue \
            SET quarantined_at = now(), \
                last_error = COALESCE(last_error, 'exceeded the attempt limit') \
          WHERE quarantined_at IS NULL AND attempts > $1",
    )
    .bind(MAX_ATTEMPTS)
    .execute(pg)
    .await?;

    if result.rows_affected() > 0 {
        tracing::error!(
            events = result.rows_affected(),
            attempts = MAX_ATTEMPTS,
            "quarantined events that could not be embedded; they are excluded from \
             similarity search and reported as such"
        );
    }

    Ok(())
}

async fn quarantine_one(pg: &PgPool, item: &Claimed, reason: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE embedding_queue SET quarantined_at = now(), last_error = $3 \
          WHERE event_id = $1 AND event_ts = $2",
    )
    .bind(item.event_id)
    .bind(item.event_ts)
    .bind(reason)
    .execute(pg)
    .await?;

    Ok(())
}

async fn report_lag(pg: &PgPool) {
    // A count over a small, self-draining table — not, as before, a scan of
    // every event after a watermark, which could not see a skipped row anyway.
    let pending: Result<(i64,), _> =
        sqlx::query_as("SELECT count(*) FROM embedding_queue WHERE quarantined_at IS NULL")
            .fetch_one(pg)
            .await;

    match pending {
        Ok((pending,)) if pending > LAG_WARNING => tracing::warn!(
            pending,
            "embedding is falling behind ingest; similarity search covers only what \
             has been embedded so far"
        ),
        Ok(_) => {}
        Err(e) => tracing::error!(error = %e, "could not measure the embedding backlog"),
    }
}

/// pgvector's text input format, or `None` if the vector cannot be stored.
///
/// Two rejections, both because the vector could not take part in a distance
/// calculation afterwards.
///
/// `f32::to_string` renders infinities and NaN as `inf` and `NaN`, which
/// pgvector refuses. Emitting one would abort the insert for the whole batch,
/// and since the batch is retried unchanged, forever.
///
/// A zero vector is accepted by pgvector and then poisons every comparison it
/// takes part in: cosine distance divides by the norm, so `<=>` answers NULL
/// rather than raising. One stored zero would return a null distance on every
/// future search that reached it, silently, with nothing in the logs.
pub fn to_vector_literal(vector: &[f32]) -> Option<String> {
    if vector.iter().any(|v| !v.is_finite()) {
        return None;
    }

    if vector.iter().all(|v| *v == 0.0) {
        return None;
    }

    let mut out = String::with_capacity(vector.len() * 8 + 2);
    out.push('[');
    for (i, value) in vector.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&value.to_string());
    }
    out.push(']');
    Some(out)
}

async fn ensure_queue_table(pg: &PgPool) -> Result<(), sqlx::Error> {
    // Created here rather than in a migration because the whole feature is
    // optional, as `event_embeddings` is.
    //
    // Deliberately *without* a foreign key to `events`. One would add an RI
    // probe and a KEY SHARE row lock to every ingested event — and ingest now
    // writes here, so anything that can fail on this table can fail an ingest.
    // It would also clone a child constraint and two triggers into every new
    // partition, taking a lock that conflicts with the very writes ingest is
    // doing. And it buys nothing: `ON DELETE CASCADE` does not fire when a
    // partition is dropped, so the cleanup it appears to promise is not real.
    // The worker's join to `events` is the integrity check, and a row with no
    // event is deleted rather than embedded.
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS embedding_queue ( \
            event_id       UUID        NOT NULL, \
            event_ts       TIMESTAMPTZ NOT NULL, \
            enqueued_at    TIMESTAMPTZ NOT NULL DEFAULT now(), \
            claimed_at     TIMESTAMPTZ, \
            attempts       INT         NOT NULL DEFAULT 0, \
            quarantined_at TIMESTAMPTZ, \
            last_error     TEXT, \
            PRIMARY KEY (event_id, event_ts) \
         )",
    )
    .execute(pg)
    .await?;

    sqlx::query(
        "CREATE INDEX IF NOT EXISTS embedding_queue_ready_idx \
         ON embedding_queue (enqueued_at, event_id) WHERE quarantined_at IS NULL",
    )
    .execute(pg)
    .await?;

    // Every row is inserted and deleted, so the default scale factor would let
    // it bloat badly before autovacuum looked at it — and the claim's index
    // scan degrades with the bloat.
    sqlx::query(
        "ALTER TABLE embedding_queue SET ( \
            autovacuum_vacuum_scale_factor = 0.0, autovacuum_vacuum_threshold = 1000)",
    )
    .execute(pg)
    .await?;

    Ok(())
}

/// The point from which coverage is complete.
async fn ensure_epoch(pg: &PgPool) -> Result<DateTime<Utc>, sqlx::Error> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS embedding_epoch ( \
            id         BOOLEAN PRIMARY KEY DEFAULT TRUE, \
            enabled_at TIMESTAMPTZ NOT NULL DEFAULT now(), \
            CONSTRAINT embedding_epoch_single_row CHECK (id) \
         )",
    )
    .execute(pg)
    .await?;

    sqlx::query("INSERT INTO embedding_epoch (id) VALUES (TRUE) ON CONFLICT (id) DO NOTHING")
        .execute(pg)
        .await?;

    // The watermark this replaces is not merely unused now — leaving it would
    // invite someone to resume from it.
    sqlx::query("DROP TABLE IF EXISTS embedding_progress")
        .execute(pg)
        .await?;

    let (enabled_at,): (DateTime<Utc>,) =
        sqlx::query_as("SELECT enabled_at FROM embedding_epoch WHERE id")
            .fetch_one(pg)
            .await?;

    Ok(enabled_at)
}

/// Queues the events that need embedding, for the caller's transaction.
///
/// Called from `chain::write_events` so it commits with the events themselves.
/// That atomicity is the entire guarantee: a queue row and its event become
/// visible at the same instant, so nothing has to reason about the order rows
/// were written in, which clock stamped them, or which snapshot saw them.
pub async fn enqueue(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ids: &[Uuid],
    stamps: &[DateTime<Utc>],
) -> Result<(), sqlx::Error> {
    if ids.is_empty() {
        return Ok(());
    }

    sqlx::query(
        "INSERT INTO embedding_queue (event_id, event_ts) \
         SELECT * FROM unnest($1::uuid[], $2::timestamptz[]) \
         ON CONFLICT (event_id, event_ts) DO NOTHING",
    )
    .bind(ids)
    .bind(stamps)
    .execute(&mut **tx)
    .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vector_literal_is_what_pgvector_parses() {
        assert_eq!(
            to_vector_literal(&[1.0, -0.5, 0.25]).as_deref(),
            Some("[1,-0.5,0.25]")
        );
    }

    /// A stored vector must round-trip its width, or the column rejects it.
    #[test]
    fn a_vector_literal_keeps_every_component() {
        let vector: Vec<f32> = (0..256).map(|i| i as f32 / 256.0).collect();
        let literal = to_vector_literal(&vector).expect("a finite vector is storable");
        assert_eq!(literal.matches(',').count(), 255);
        assert!(literal.starts_with('[') && literal.ends_with(']'));
    }

    /// pgvector refuses these, and an insert that refuses is retried unchanged
    /// forever — so they must never reach it.
    #[test]
    fn a_non_finite_vector_is_refused_rather_than_rendered() {
        assert_eq!(to_vector_literal(&[1.0, f32::NAN]), None);
        assert_eq!(to_vector_literal(&[f32::INFINITY, 0.0]), None);
        assert_eq!(to_vector_literal(&[f32::NEG_INFINITY]), None);
    }

    /// pgvector stores this happily and then answers NULL for every distance
    /// against it, since cosine divides by the norm. A null distance is not an
    /// error anywhere in the stack, so it travels to the client unremarked —
    /// which is how this first surfaced, as a crash in the dashboard.
    #[test]
    fn a_zero_vector_is_refused_rather_than_rendered() {
        assert_eq!(to_vector_literal(&[0.0, 0.0, 0.0]), None);
        assert_eq!(to_vector_literal(&[0.0]), None);
        assert!(to_vector_literal(&[0.0, 0.0, 0.1]).is_some());
    }
}
