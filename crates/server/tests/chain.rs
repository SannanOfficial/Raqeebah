//! The claim the product is built on: events are appended, never edited, and
//! anything that edits them is detectable.
//!
//! These are the tests unit tests structurally cannot reach. The hash functions
//! are already covered as pure functions; what is not covered is whether a real
//! chain, written through real HTTP into real Postgres, still verifies — and
//! whether a real `UPDATE` against it is actually caught.

mod harness;

use harness::{TestServer, batch, event, run_id};
use serde_json::Value;

/// A viewer can verify, so this is the cheapest session that reaches the route.
async fn session(server: &TestServer, email: &str) -> String {
    server.seed_session(email, server::users::Role::Admin).await
}

fn findings(report: &Value) -> &Vec<Value> {
    report["findings"]
        .as_array()
        .unwrap_or_else(|| panic!("no findings array in {report}"))
}

fn kinds(report: &Value) -> Vec<&str> {
    findings(report)
        .iter()
        .map(|f| f["kind"].as_str().unwrap_or("<no kind>"))
        .collect()
}

/// Writes a three-event run and signs it.
async fn seeded_chain(server: &mut TestServer) -> harness::Credentials {
    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    let response = server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![
                event(&run, "k1", "init", None),
                event(&run, "k2", "log", Some("working")),
                event(&run, "k3", "success", None),
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);

    server.flush_signatures().await;
    creds
}

/// The end-to-end claim.
///
/// `signatures_checked > 0` is the assertion that matters. `verified` is just
/// `findings.is_empty()`, so a chain that was never signed at all passes
/// trivially — a test asserting only `verified` would keep passing with the
/// signing worker entirely broken.
#[tokio::test]
async fn a_written_chain_verifies_and_is_actually_signed() {
    let Some(mut server) = TestServer::start().await else {
        return;
    };
    let creds = seeded_chain(&mut server).await;
    let cookie = session(&server, "verifier@example.com").await;

    let response = server
        .get_as(&format!("/verify/{}", creds.service_id), &cookie)
        .await;

    assert_eq!(response.status, 200, "{}", response.body);
    let report = response.json();

    assert_eq!(report["verified"], true, "findings: {:?}", kinds(&report));
    assert_eq!(report["events_checked"], 3);
    assert!(
        report["signatures_checked"].as_i64().unwrap() > 0,
        "the chain was never signed, so verification proved nothing"
    );

    server.finish().await;
}

#[tokio::test]
async fn altering_a_message_is_detected() {
    let Some(mut server) = TestServer::start().await else {
        return;
    };
    let creds = seeded_chain(&mut server).await;
    let cookie = session(&server, "verifier@example.com").await;

    sqlx::query("UPDATE events SET message = 'tampered' WHERE service_id = $1 AND status = 'log'")
        .bind(creds.service_id)
        .execute(&server.pool)
        .await
        .expect("could not tamper");

    let report = server
        .get_as(&format!("/verify/{}", creds.service_id), &cookie)
        .await
        .json();

    assert_eq!(report["verified"], false);
    assert!(
        kinds(&report).contains(&"content_hash_mismatch"),
        "expected a content hash mismatch, got {:?}",
        kinds(&report)
    );

    server.finish().await;
}

/// One altered row must produce one finding, not a cascade.
///
/// Verification deliberately continues from the *stored* hash rather than the
/// recomputed one, so the damage stays localised and a reader can see exactly
/// which record was touched. Recomputing forward instead would mark every
/// subsequent row as broken and bury the evidence.
#[tokio::test]
async fn one_altered_row_produces_one_finding() {
    let Some(mut server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    let events: Vec<_> = (0..10)
        .map(|i| event(&run, &format!("k{i}"), "log", Some(&format!("line {i}"))))
        .collect();
    let response = server
        .post_signed("/events/batch", &creds, &batch(events))
        .await;
    assert_eq!(response.status, 200, "{}", response.body);
    server.flush_signatures().await;

    let cookie = session(&server, "verifier@example.com").await;

    sqlx::query(
        "UPDATE events SET message = 'tampered' \
         WHERE service_id = $1 AND sequence_number = 5",
    )
    .bind(creds.service_id)
    .execute(&server.pool)
    .await
    .expect("could not tamper");

    let report = server
        .get_as(&format!("/verify/{}", creds.service_id), &cookie)
        .await
        .json();

    let content_mismatches = findings(&report)
        .iter()
        .filter(|f| f["kind"] == "content_hash_mismatch")
        .count();

    assert_eq!(
        content_mismatches,
        1,
        "one altered row should implicate one record, got {:?}",
        kinds(&report)
    );

    server.finish().await;
}

#[tokio::test]
async fn rewriting_a_chain_hash_is_detected() {
    let Some(mut server) = TestServer::start().await else {
        return;
    };
    let creds = seeded_chain(&mut server).await;
    let cookie = session(&server, "verifier@example.com").await;

    sqlx::query(
        "UPDATE events SET chain_hash = repeat('0', 64) \
         WHERE service_id = $1 AND sequence_number = 2",
    )
    .bind(creds.service_id)
    .execute(&server.pool)
    .await
    .expect("could not tamper");

    let report = server
        .get_as(&format!("/verify/{}", creds.service_id), &cookie)
        .await
        .json();

    assert_eq!(report["verified"], false);
    assert!(
        kinds(&report).contains(&"chain_hash_mismatch"),
        "expected a chain hash mismatch, got {:?}",
        kinds(&report)
    );

    server.finish().await;
}

/// Removing a record from the middle is the attack the sequence numbers exist
/// to make impossible to hide.
#[tokio::test]
async fn deleting_a_record_is_detected_as_a_gap() {
    let Some(mut server) = TestServer::start().await else {
        return;
    };
    let creds = seeded_chain(&mut server).await;
    let cookie = session(&server, "verifier@example.com").await;

    sqlx::query("DELETE FROM events WHERE service_id = $1 AND sequence_number = 2")
        .bind(creds.service_id)
        .execute(&server.pool)
        .await
        .expect("could not delete");

    let report = server
        .get_as(&format!("/verify/{}", creds.service_id), &cookie)
        .await
        .json();

    assert_eq!(report["verified"], false);
    assert!(
        kinds(&report).contains(&"sequence_gap"),
        "expected a sequence gap, got {:?}",
        kinds(&report)
    );

    server.finish().await;
}

/// A signature made by a key this server does not hold cannot be trusted, even
/// though it is a perfectly well-formed signature.
#[tokio::test]
async fn a_signature_from_an_unknown_key_is_detected() {
    let Some(mut server) = TestServer::start().await else {
        return;
    };
    let creds = seeded_chain(&mut server).await;
    let cookie = session(&server, "verifier@example.com").await;

    sqlx::query("UPDATE chain_signatures SET public_key_id = 'deadbeef' WHERE service_id = $1")
        .bind(creds.service_id)
        .execute(&server.pool)
        .await
        .expect("could not tamper");

    let report = server
        .get_as(&format!("/verify/{}", creds.service_id), &cookie)
        .await
        .json();

    assert_eq!(report["verified"], false);
    assert!(
        kinds(&report).contains(&"unknown_signing_key"),
        "expected an unknown signing key, got {:?}",
        kinds(&report)
    );

    server.finish().await;
}

/// The property the CLI's crash recovery depends on.
///
/// A wrapper that dies after delivering a batch but before recording that it
/// did will resend it byte for byte. That must cost nothing: no duplicate rows,
/// no advanced sequence, no second chain link.
#[tokio::test]
async fn replaying_a_batch_inserts_nothing_and_advances_nothing() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    // The identical bytes both times, which is what the buffer guarantees.
    let payload = batch(vec![
        event(&run, "k1", "init", None),
        event(&run, "k2", "log", Some("working")),
    ]);

    let first = server.post_signed("/events/batch", &creds, &payload).await;
    assert_eq!(first.status, 200, "{}", first.body);
    let first = first.json();
    assert_eq!(first["inserted"], 2);
    assert_eq!(first["duplicates"], 0);

    let second = server.post_signed("/events/batch", &creds, &payload).await;
    assert_eq!(second.status, 200, "{}", second.body);
    let second = second.json();
    assert_eq!(second["inserted"], 0, "a replay must insert nothing");
    assert_eq!(second["duplicates"], 2);

    let (count,): (i64,) = sqlx::query_as("SELECT count(*) FROM events WHERE service_id = $1")
        .bind(creds.service_id)
        .fetch_one(&server.pool)
        .await
        .unwrap();
    assert_eq!(count, 2, "a replay must not leave extra rows behind");

    let (head,): (i64,) =
        sqlx::query_as("SELECT max(sequence_number) FROM events WHERE service_id = $1")
            .bind(creds.service_id)
            .fetch_one(&server.pool)
            .await
            .unwrap();
    assert_eq!(head, 2, "a replay must not advance the chain");

    server.finish().await;
}

/// A run's terminal status is at most once, enforced ahead of the write rather
/// than by the index — the index carries `timestamp`, so it cannot do this on
/// its own.
#[tokio::test]
async fn a_second_terminal_event_for_a_run_is_not_recorded_twice() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    let first = server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![event(&run, "k1", "success", None)]),
        )
        .await;
    assert_eq!(first.json()["inserted"], 1);

    // A different idempotency key and a later timestamp, so only the
    // application-level check can catch this.
    let second = server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![event(&run, "different-key", "success", None)]),
        )
        .await;
    assert_eq!(second.status, 200, "{}", second.body);
    assert_eq!(second.json()["inserted"], 0);

    let (count,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM events WHERE service_id = $1 AND status = 'success'")
            .bind(creds.service_id)
            .fetch_one(&server.pool)
            .await
            .unwrap();
    assert_eq!(count, 1);

    server.finish().await;
}
