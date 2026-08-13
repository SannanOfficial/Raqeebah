//! Similarity search, end to end.
//!
//! These skip unless pgvector is installed *and* the dev model has been
//! provisioned, since neither is guaranteed on a fresh machine. The skip is
//! printed rather than silent, and CI without a database still fails loudly.

mod harness;

use harness::{TestServer, batch, event, run_id};
use serde_json::json;

/// Waits for the worker to embed everything outstanding.
///
/// It polls rather than sleeping a fixed time — the worker is a background loop
/// on a one-second idle tick, so a fixed sleep would be either slow or flaky.
async fn wait_for_embeddings(server: &TestServer, expected: i64) -> i64 {
    for _ in 0..60 {
        let (count,): (i64,) = sqlx::query_as("SELECT count(*) FROM event_embeddings")
            .fetch_one(&server.pool)
            .await
            .expect("could not count embeddings");

        if count >= expected {
            return count;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }

    sqlx::query_as::<_, (i64,)>("SELECT count(*) FROM event_embeddings")
        .fetch_one(&server.pool)
        .await
        .expect("could not count embeddings")
        .0
}

#[tokio::test]
async fn messages_are_embedded_and_lifecycle_events_are_not() {
    let Some(mut server) = TestServer::with_vector().await else {
        return;
    };
    server.start_embedding().await;

    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    let response = server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![
                event(&run, "k1", "init", None),
                event(&run, "k2", "log", Some("connection refused to postgres")),
                event(&run, "k3", "log", Some("retrying the database connection")),
                event(&run, "k4", "success", None),
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);

    let embedded = wait_for_embeddings(&server, 2).await;

    // Two messages, two vectors. `init` and `success` carry no text, so there
    // is nothing to embed and nothing should be stored for them.
    assert_eq!(embedded, 2, "only events with a message should be embedded");

    server.finish().await;
}

#[tokio::test]
async fn similar_events_come_back_ranked_by_distance() {
    let Some(mut server) = TestServer::with_vector().await else {
        return;
    };
    server.start_embedding().await;

    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![
                event(&run, "k1", "log", Some("connection refused to postgres")),
                event(
                    &run,
                    "k2",
                    "log",
                    Some("could not connect to the postgres database"),
                ),
                event(&run, "k3", "log", Some("user alice changed her avatar")),
            ]),
        )
        .await;

    wait_for_embeddings(&server, 3).await;

    let (seed,): (uuid::Uuid,) =
        sqlx::query_as("SELECT id FROM events WHERE message = 'connection refused to postgres'")
            .fetch_one(&server.pool)
            .await
            .expect("the seed event should exist");

    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

    let response = server
        .post_json_as(
            "/events/similar",
            &cookie,
            &json!({ "project_id": creds.project_id, "like_event_id": seed }).to_string(),
        )
        .await;

    assert_eq!(response.status, 200, "{}", response.body);
    let body = response.json();
    let matches = body["matches"].as_array().expect("matches array");

    // The seed is excluded — it is always its own nearest neighbour and saying
    // so tells the reader nothing.
    assert!(
        matches.iter().all(|m| m["id"] != seed.to_string()),
        "the seed must not match itself"
    );

    assert!(!matches.is_empty(), "expected some neighbours: {body}");

    // Ascending distance, and the database error must beat the avatar change.
    let distances: Vec<f64> = matches
        .iter()
        .map(|m| m["distance"].as_f64().expect("a distance"))
        .collect();
    assert!(
        distances.windows(2).all(|w| w[0] <= w[1]),
        "results must be ordered by distance: {distances:?}"
    );

    let first = matches[0]["message"].as_str().unwrap_or_default();
    assert!(
        first.contains("postgres"),
        "the closest match to a database error should be the other database \
         error, got {first:?}"
    );

    // Coverage is reported so the UI can say what was actually searched.
    assert_eq!(body["eligible"], 3);
    assert_eq!(body["embedded"], 3);
    assert_eq!(body["pending"], 0);
    assert_eq!(body["quarantined"], 0);

    server.finish().await;
}

/// The redaction guarantee, asserted rather than assumed.
///
/// An embedding is a lossy copy of the message. Leaving one behind after a
/// tombstone would let someone confirm a guess about destroyed content by
/// embedding it and comparing distance — precisely what the content salt exists
/// to prevent.
#[tokio::test]
async fn tombstoning_destroys_the_embedding() {
    let Some(mut server) = TestServer::with_vector().await else {
        return;
    };
    server.start_embedding().await;

    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![event(
                &run,
                "k1",
                "log",
                Some("a secret to be erased"),
            )]),
        )
        .await;

    wait_for_embeddings(&server, 1).await;

    let (event_id, event_ts): (uuid::Uuid, chrono::DateTime<chrono::Utc>) =
        sqlx::query_as("SELECT id, timestamp FROM events WHERE message IS NOT NULL")
            .fetch_one(&server.pool)
            .await
            .expect("the event should exist");

    // Straight through the SECURITY DEFINER function, which is where the
    // erasure lives so it cannot be skipped.
    sqlx::query("SELECT tombstone_event($1, $2, NULL, 'tester', 'test', $3, 'h', 'c')")
        .bind(event_id)
        .bind(event_ts)
        .bind(1_i64)
        .execute(&server.pool)
        .await
        .expect("tombstone should succeed");

    let (remaining,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM event_embeddings WHERE event_id = $1")
            .bind(event_id)
            .fetch_one(&server.pool)
            .await
            .unwrap();

    assert_eq!(
        remaining, 0,
        "a redacted event must not keep an embedding of the message it lost"
    );

    server.finish().await;
}

/// The race: redaction happening before the worker reaches the event.
///
/// The claim query filters on `message IS NOT NULL`, so a tombstoned event is
/// never picked up — but that ordering is easy to break, and breaking it would
/// write an embedding of content that was already supposed to be gone.
#[tokio::test]
async fn an_event_tombstoned_before_embedding_never_gets_one() {
    let Some(mut server) = TestServer::with_vector().await else {
        return;
    };

    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    // Written while the worker is not running.
    server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![event(
                &run,
                "k1",
                "log",
                Some("erased before embedding"),
            )]),
        )
        .await;

    let (event_id, event_ts): (uuid::Uuid, chrono::DateTime<chrono::Utc>) =
        sqlx::query_as("SELECT id, timestamp FROM events WHERE message IS NOT NULL")
            .fetch_one(&server.pool)
            .await
            .expect("the event should exist");

    sqlx::query("SELECT tombstone_event($1, $2, NULL, 'tester', 'test', $3, 'h', 'c')")
        .bind(event_id)
        .bind(event_ts)
        .bind(1_i64)
        .execute(&server.pool)
        .await
        .expect("tombstone should succeed");

    // Only now does the worker start, and it must find nothing to do.
    server.start_embedding().await;
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;

    let (count,): (i64,) = sqlx::query_as("SELECT count(*) FROM event_embeddings")
        .fetch_one(&server.pool)
        .await
        .unwrap();

    assert_eq!(
        count, 0,
        "content destroyed before embedding must never acquire a vector"
    );

    server.finish().await;
}

#[tokio::test]
async fn a_seed_from_another_project_is_not_found() {
    let Some(mut server) = TestServer::with_vector().await else {
        return;
    };
    server.start_embedding().await;

    let mine = server.seed_service("mine", "billing").await;
    let theirs = server.seed_service("theirs", "billing").await;
    let run = run_id();

    server
        .post_signed(
            "/events/batch",
            &theirs,
            &batch(vec![event(&run, "k1", "log", Some("their private line"))]),
        )
        .await;

    wait_for_embeddings(&server, 1).await;

    let (foreign,): (uuid::Uuid,) =
        sqlx::query_as("SELECT id FROM events WHERE message = 'their private line'")
            .fetch_one(&server.pool)
            .await
            .unwrap();

    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

    let response = server
        .post_json_as(
            "/events/similar",
            &cookie,
            &json!({ "project_id": mine.project_id, "like_event_id": foreign }).to_string(),
        )
        .await;

    // Not a 200 with zero results — that would still confirm the id exists.
    assert_eq!(response.status, 404, "{}", response.body);

    server.finish().await;
}

#[tokio::test]
async fn free_text_search_finds_related_events() {
    let Some(mut server) = TestServer::with_vector().await else {
        return;
    };
    server.start_embedding().await;

    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![
                event(&run, "k1", "log", Some("payment declined card expired")),
                event(&run, "k2", "log", Some("disk usage above threshold")),
            ]),
        )
        .await;

    wait_for_embeddings(&server, 2).await;

    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

    let response = server
        .post_json_as(
            "/events/similar",
            &cookie,
            &json!({ "project_id": creds.project_id, "text": "credit card was rejected" })
                .to_string(),
        )
        .await;

    assert_eq!(response.status, 200, "{}", response.body);
    let matches = response.json()["matches"].as_array().cloned().unwrap();
    let closest = matches[0]["message"].as_str().unwrap_or_default();

    assert!(
        closest.contains("payment"),
        "a card rejection query should surface the payment line first, got {closest:?}"
    );

    server.finish().await;
}

#[tokio::test]
async fn the_request_must_name_exactly_one_target() {
    let Some(server) = TestServer::with_vector().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;
    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

    for body in [
        json!({ "project_id": creds.project_id }),
        json!({
            "project_id": creds.project_id,
            "like_event_id": uuid::Uuid::new_v4(),
            "text": "both at once"
        }),
    ] {
        let response = server
            .post_json_as("/events/similar", &cookie, &body.to_string())
            .await;
        assert_eq!(response.status, 400, "{}", response.body);
        assert_eq!(response.error_code(), "bad_request");
    }

    server.finish().await;
}

/// With the feature off, the endpoint says so rather than returning nothing —
/// and the dashboard hides the control on the strength of `/capabilities`.
#[tokio::test]
async fn similarity_is_refused_when_the_feature_is_off() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;
    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

    let response = server
        .post_json_as(
            "/events/similar",
            &cookie,
            &json!({ "project_id": creds.project_id, "text": "anything" }).to_string(),
        )
        .await;

    assert_eq!(response.status, 501, "{}", response.body);
    assert_eq!(response.error_code(), "feature_unavailable");

    let capabilities = server.get_as("/capabilities", &cookie).await;
    assert_eq!(capabilities.status, 200);
    assert_eq!(capabilities.json()["vector"], false);

    server.finish().await;
}

/// Counts what "complete coverage" actually means, in one query.
///
/// An event with a message, recorded since the feature was enabled, that has
/// neither an embedding nor a queue row, is a permanently lost event. This must
/// be zero at all times.
async fn gaps(server: &TestServer) -> i64 {
    sqlx::query_as::<_, (i64,)>(
        "SELECT count(*) FROM events e \
           LEFT JOIN event_embeddings ee ON ee.event_id = e.id AND ee.event_ts = e.timestamp \
           LEFT JOIN embedding_queue  q  ON  q.event_id = e.id AND  q.event_ts = e.timestamp \
          WHERE e.message IS NOT NULL AND ee.event_id IS NULL AND q.event_id IS NULL",
    )
    .fetch_one(&server.pool)
    .await
    .expect("the gap query should run")
    .0
}

/// The bug this whole design exists to fix.
///
/// `events.created_at` defaults to `now()`, which is Postgres *transaction
/// start* time, while a row becomes visible at *commit*. So a transaction that
/// begins earlier can commit later. The old worker ordered by `created_at` and
/// kept a monotone watermark, so those rows landed permanently behind it and
/// were never embedded — silently, forever, taking the whole transaction with
/// them.
///
/// Here A begins first, B begins second and commits first, the worker runs and
/// passes B, and only then does A commit. Under the watermark design A is lost.
#[tokio::test]
async fn an_earlier_transaction_that_commits_late_is_still_embedded() {
    let Some(mut server) = TestServer::with_vector().await else {
        return;
    };

    let early = server.seed_service("acme", "early").await;
    let late = server.seed_service("acme", "late").await;

    // A begins first, so every row it writes is stamped with the earlier
    // `created_at` — the stamp that used to doom it.
    let mut tx_a = server.pool.begin().await.expect("begin A");
    sqlx::query("SELECT 1")
        .execute(&mut *tx_a)
        .await
        .expect("pin A's transaction timestamp");

    tokio::time::sleep(std::time::Duration::from_millis(50)).await;

    let mut tx_b = server.pool.begin().await.expect("begin B");
    server::chain::write_events(
        &mut tx_b,
        late.service_id,
        &[incoming("b1", "the later transaction commits first")],
        true,
    )
    .await
    .expect("B writes");
    tx_b.commit().await.expect("commit B");

    // The worker sees B and moves past it.
    server.start_embedding().await;
    wait_for_embeddings(&server, 1).await;

    // Only now does A land, behind B in `created_at` and ahead of it in time.
    server::chain::write_events(
        &mut tx_a,
        early.service_id,
        &[incoming("a1", "the earlier transaction commits last")],
        true,
    )
    .await
    .expect("A writes");
    tx_a.commit().await.expect("commit A");

    let embedded = wait_for_embeddings(&server, 2).await;

    assert_eq!(
        embedded, 2,
        "an event whose transaction started earlier but committed later must \
         still be embedded; this is the ordering bug the queue exists to remove"
    );
    assert_eq!(gaps(&server).await, 0);

    server.finish().await;
}

/// Coverage must not depend on the worker being alive when the event is written.
#[tokio::test]
async fn events_written_while_the_worker_is_stopped_are_embedded_when_it_starts() {
    let Some(mut server) = TestServer::with_vector().await else {
        return;
    };

    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![
                event(&run, "k1", "log", Some("written before the worker existed")),
                event(&run, "k2", "log", Some("and so was this one")),
            ]),
        )
        .await;

    // Queued durably, in the same transaction as the events themselves.
    let (queued,): (i64,) = sqlx::query_as("SELECT count(*) FROM embedding_queue")
        .fetch_one(&server.pool)
        .await
        .unwrap();
    assert_eq!(queued, 2, "the queue row commits with the event, not later");

    server.start_embedding().await;
    assert_eq!(wait_for_embeddings(&server, 2).await, 2);
    assert_eq!(gaps(&server).await, 0);

    server.finish().await;
}

/// The redaction barrier, tested as a barrier rather than as a timing accident.
///
/// The worker takes the queue row and writes the vector in one statement, so
/// whoever removes the row owns the embedding. `tombstone_event` deletes that
/// row *first*, which means it must block while the worker holds it. If it did
/// not, redaction could complete while an embedding of the destroyed message
/// was still on its way to being written.
#[tokio::test]
async fn tombstoning_blocks_on_a_queue_row_the_worker_is_holding() {
    let Some(server) = TestServer::with_vector().await else {
        return;
    };

    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![event(&run, "k1", "log", Some("a secret in flight"))]),
        )
        .await;

    let (event_id, event_ts): (uuid::Uuid, chrono::DateTime<chrono::Utc>) =
        sqlx::query_as("SELECT id, timestamp FROM events WHERE message IS NOT NULL")
            .fetch_one(&server.pool)
            .await
            .expect("the event exists");

    // Stand in for the worker holding the row across its store statement.
    let mut holder = server.pool.begin().await.expect("begin holder");
    sqlx::query("SELECT 1 FROM embedding_queue WHERE event_id = $1 FOR UPDATE")
        .bind(event_id)
        .execute(&mut *holder)
        .await
        .expect("hold the queue row");

    let pool = server.pool.clone();
    let tombstone = tokio::spawn(async move {
        sqlx::query("SELECT tombstone_event($1, $2, NULL, 'tester', 'test', $3, 'h', 'c')")
            .bind(event_id)
            .bind(event_ts)
            .bind(1_i64)
            .execute(&pool)
            .await
    });

    // It must not be able to finish while the row is held.
    let raced =
        tokio::time::timeout(std::time::Duration::from_millis(750), &mut { tombstone }).await;

    assert!(
        raced.is_err(),
        "tombstoning must block on a queue row the worker is holding; if it \
         completes here, redaction can race ahead of an embedding still being \
         written and leave a vector of destroyed text behind"
    );

    holder.rollback().await.expect("release the row");

    server.finish().await;
}

/// A poison item must be set aside, not left at the head of the queue.
///
/// The attempt counter is incremented when a row is *claimed*, before any work
/// is attempted, precisely so that an input which kills the process — an OOM, a
/// panic inside the model — is still counted. A counter incremented on failure
/// would sit at zero forever while the same row crashed the worker on every
/// restart, and everything behind it would never be embedded.
#[tokio::test]
async fn a_poisoned_item_is_quarantined_and_the_queue_keeps_draining() {
    let Some(mut server) = TestServer::with_vector().await else {
        return;
    };

    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![
                event(&run, "k1", "log", Some("the poisoned line")),
                event(&run, "k2", "log", Some("the line behind it")),
            ]),
        )
        .await;

    let (poisoned,): (uuid::Uuid,) =
        sqlx::query_as("SELECT id FROM events WHERE message = 'the poisoned line'")
            .fetch_one(&server.pool)
            .await
            .unwrap();

    // As though it had already been claimed and lost the process every time.
    sqlx::query("UPDATE embedding_queue SET attempts = 99 WHERE event_id = $1")
        .bind(poisoned)
        .execute(&server.pool)
        .await
        .expect("age the attempt count");

    server.start_embedding().await;
    wait_for_embeddings(&server, 1).await;

    let (quarantined,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM embedding_queue WHERE quarantined_at IS NOT NULL")
            .fetch_one(&server.pool)
            .await
            .unwrap();

    assert_eq!(quarantined, 1, "the exhausted item should be set aside");

    let (embedded_other,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM event_embeddings ee JOIN events e \
           ON e.id = ee.event_id WHERE e.message = 'the line behind it'",
    )
    .fetch_one(&server.pool)
    .await
    .unwrap();

    assert_eq!(
        embedded_other, 1,
        "a poisoned item must not block everything queued behind it"
    );

    server.finish().await;
}

/// Coverage is reported against what was actually eligible.
#[tokio::test]
async fn coverage_counts_only_events_the_feature_could_ever_have_seen() {
    let Some(mut server) = TestServer::with_vector().await else {
        return;
    };
    server.start_embedding().await;

    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![
                event(&run, "k1", "init", None),
                event(&run, "k2", "log", Some("one real line")),
            ]),
        )
        .await;

    wait_for_embeddings(&server, 1).await;

    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

    let response = server
        .post_json_as(
            "/events/similar",
            &cookie,
            &json!({ "project_id": creds.project_id, "text": "a real line" }).to_string(),
        )
        .await;

    let body = response.json();

    // The lifecycle event is not eligible: it carries no message and never
    // could have had an embedding.
    assert_eq!(body["eligible"], 1, "{body}");
    assert_eq!(body["embedded"], 1, "{body}");
    assert_eq!(gaps(&server).await, 0);

    server.finish().await;
}

fn incoming(key: &str, message: &str) -> server::chain::IncomingEvent {
    server::chain::IncomingEvent {
        idempotency_key: key.to_string(),
        run_id: run_id(),
        status: "log".to_string(),
        message: Some(message.to_string()),
        metadata: serde_json::json!({}),
        timestamp: chrono::Utc::now(),
    }
}

/// The delete order inside `tombstone_event` is a barrier, not housekeeping.
///
/// The worker removes the queue row and writes the vector in one statement.
/// `tombstone_event` therefore deletes the queue row **first**, so it blocks
/// until that statement commits and its own `DELETE FROM event_embeddings` then
/// runs on a snapshot that can see the vector. Delete the embedding first and
/// the hole reopens: that delete would run before the block, against a snapshot
/// predating the worker's commit, and the embedding of a destroyed message
/// would survive its own redaction.
#[tokio::test]
async fn redaction_removes_an_embedding_written_while_it_was_waiting() {
    let Some(server) = TestServer::with_vector().await else {
        return;
    };

    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![event(&run, "k1", "log", Some("erase me"))]),
        )
        .await;

    let (event_id, event_ts): (uuid::Uuid, chrono::DateTime<chrono::Utc>) =
        sqlx::query_as("SELECT id, timestamp FROM events WHERE message IS NOT NULL")
            .fetch_one(&server.pool)
            .await
            .expect("the event exists");

    // Exactly what the worker's store statement holds mid-flight: the queue row
    // locked, and the vector written but not yet committed.
    let mut worker = server.pool.begin().await.expect("begin worker");
    sqlx::query("SELECT 1 FROM embedding_queue WHERE event_id = $1 FOR UPDATE")
        .bind(event_id)
        .execute(&mut *worker)
        .await
        .expect("hold the queue row");
    sqlx::query(
        "INSERT INTO event_embeddings (event_id, event_ts, embedding) \
         SELECT $1, $2, ('[' || array_to_string(array_fill(0.1::real, ARRAY[a.atttypmod]), ',') \
                || ']')::vector \
           FROM pg_attribute a \
          WHERE a.attrelid = 'event_embeddings'::regclass AND a.attname = 'embedding'",
    )
    .bind(event_id)
    .bind(event_ts)
    .execute(&mut *worker)
    .await
    .expect("write the vector");

    let pool = server.pool.clone();
    let tombstone = tokio::spawn(async move {
        sqlx::query("SELECT tombstone_event($1, $2, NULL, 'tester', 'test', $3, 'h', 'c')")
            .bind(event_id)
            .bind(event_ts)
            .bind(1_i64)
            .execute(&pool)
            .await
    });

    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    worker.commit().await.expect("the worker commits");

    tombstone
        .await
        .expect("the tombstone task")
        .expect("tombstoning should succeed once the worker releases the row");

    let (remaining,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM event_embeddings WHERE event_id = $1")
            .bind(event_id)
            .fetch_one(&server.pool)
            .await
            .unwrap();

    assert_eq!(
        remaining, 0,
        "a vector committed while redaction was blocked on the queue row must \
         still be destroyed; if this fails, the two deletes in tombstone_event \
         are in the wrong order and redaction is defeated"
    );

    server.finish().await;
}
