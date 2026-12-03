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

/// Every checkpoint is signed twice, and the second signature is a real
/// ML-DSA-65 one rather than a column that happens to be populated.
#[tokio::test]
async fn every_checkpoint_carries_a_post_quantum_signature() {
    let Some(mut server) = TestServer::start().await else {
        return;
    };
    let creds = seeded_chain(&mut server).await;

    let rows: Vec<(Option<Vec<u8>>, Option<String>)> = sqlx::query_as(
        "SELECT pq_signature, pq_public_key_id FROM chain_signatures WHERE service_id = $1",
    )
    .bind(creds.service_id)
    .fetch_all(&server.pool)
    .await
    .expect("could not read the signatures");

    assert!(!rows.is_empty(), "the chain was never signed");

    for (signature, key_id) in rows {
        assert_eq!(
            signature
                .expect("a checkpoint has no ML-DSA signature")
                .len(),
            3309,
            "not the length of an ML-DSA-65 signature"
        );
        assert!(
            key_id
                .expect("a checkpoint has no ML-DSA key id")
                .starts_with("ml-dsa-65:")
        );
    }

    server.finish().await;
}

/// The downgrade. Someone able to forge Ed25519 has no reason to forge ML-DSA
/// as well if leaving it out is accepted — so leaving it out must not be.
#[tokio::test]
async fn stripping_the_post_quantum_signature_is_detected() {
    let Some(mut server) = TestServer::start().await else {
        return;
    };
    let creds = seeded_chain(&mut server).await;
    let cookie = session(&server, "verifier@example.com").await;

    sqlx::query(
        "UPDATE chain_signatures SET pq_signature = NULL, pq_public_key_id = NULL \
          WHERE service_id = $1",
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
        kinds(&report).contains(&"missing_post_quantum_signature"),
        "expected a missing post-quantum signature, got {:?}",
        kinds(&report)
    );

    server.finish().await;
}

/// One flipped bit, in a signature that is otherwise the right shape and sits
/// beside an Ed25519 signature that still verifies.
#[tokio::test]
async fn an_altered_post_quantum_signature_is_detected() {
    let Some(mut server) = TestServer::start().await else {
        return;
    };
    let creds = seeded_chain(&mut server).await;
    let cookie = session(&server, "verifier@example.com").await;

    sqlx::query(
        "UPDATE chain_signatures \
            SET pq_signature = set_byte(pq_signature, 7, get_byte(pq_signature, 7) # 1) \
          WHERE service_id = $1",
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
    assert_eq!(
        kinds(&report),
        vec!["invalid_post_quantum_signature"],
        "the Ed25519 signature was untouched, so this should be the only finding"
    );

    server.finish().await;
}

#[tokio::test]
async fn a_post_quantum_signature_from_an_unknown_key_is_detected() {
    let Some(mut server) = TestServer::start().await else {
        return;
    };
    let creds = seeded_chain(&mut server).await;
    let cookie = session(&server, "verifier@example.com").await;

    sqlx::query(
        "UPDATE chain_signatures SET pq_public_key_id = 'ml-dsa-65:deadbeef' \
          WHERE service_id = $1",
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
        findings(&report).iter().any(|f| {
            f["kind"] == "unknown_signing_key" && f["public_key_id"] == "ml-dsa-65:deadbeef"
        }),
        "expected the unknown ML-DSA key to be named, got {report}"
    );

    server.finish().await;
}

/// Puts a chain's checkpoints back to how an earlier version of the server left
/// them: an Ed25519 signature and nothing else.
async fn strip_post_quantum_signatures(server: &TestServer) {
    for table in ["chain_signatures", "audit_signatures"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET pq_signature = NULL, pq_public_key_id = NULL"
        )))
        .execute(&server.pool)
        .await
        .expect("could not strip the signatures");
    }
}

/// The upgrade path, on both chains: checkpoints that predate ML-DSA are
/// countersigned on the first start, and verify afterwards.
#[tokio::test]
async fn checkpoints_from_before_the_upgrade_are_countersigned() {
    let Some(mut server) = TestServer::start().await else {
        return;
    };
    let creds = seeded_chain(&mut server).await;
    let cookie = session(&server, "verifier@example.com").await;

    // Registering a service is an administrative act, so it lands on the audit
    // chain and gives that chain a checkpoint of its own.
    let response = server
        .post_json_as(
            "/services/register",
            &cookie,
            r#"{"project_name":"acme","process_name":"ledger"}"#,
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);
    server.flush_signatures().await;

    strip_post_quantum_signatures(&server).await;

    let before = server.get_as("/verify/audit", &cookie).await.json();
    assert!(
        kinds(&before).contains(&"missing_post_quantum_signature"),
        "the audit chain should report its stripped checkpoint, got {:?}",
        kinds(&before)
    );

    match server.countersign().await {
        server::countersign::Outcome::Done {
            countersigned,
            rejected,
        } => {
            assert!(countersigned >= 2, "one checkpoint on each chain at least");
            assert_eq!(rejected, 0);
        }
        other => panic!("expected the countersigning to run, got {other:?}"),
    }

    let events = server
        .get_as(&format!("/verify/{}", creds.service_id), &cookie)
        .await
        .json();
    assert_eq!(events["verified"], true, "findings: {:?}", kinds(&events));
    assert!(events["signatures_checked"].as_i64().unwrap() > 0);

    let audit = server.get_as("/verify/audit", &cookie).await.json();
    assert_eq!(audit["verified"], true, "findings: {:?}", kinds(&audit));
    assert!(audit["signatures_checked"].as_i64().unwrap() > 0);

    server.finish().await;
}

/// The property that keeps countersigning from becoming a laundering service.
///
/// A checkpoint that turns up without an ML-DSA signature *after* the upgrade
/// was not written by this server. If a restart quietly signed it, forging
/// Ed25519 and waiting would be all it took to get a post-quantum signature on
/// a rewritten chain.
#[tokio::test]
async fn countersigning_happens_once_and_never_again() {
    let Some(mut server) = TestServer::start().await else {
        return;
    };
    let creds = seeded_chain(&mut server).await;
    let cookie = session(&server, "verifier@example.com").await;

    assert!(matches!(
        server.countersign().await,
        server::countersign::Outcome::Done { .. }
    ));

    strip_post_quantum_signatures(&server).await;

    assert_eq!(
        server.countersign().await,
        server::countersign::Outcome::AlreadyDone
    );

    let report = server
        .get_as(&format!("/verify/{}", creds.service_id), &cookie)
        .await
        .json();

    assert_eq!(report["verified"], false);
    assert!(
        kinds(&report).contains(&"missing_post_quantum_signature"),
        "a second run must not have signed the stripped checkpoint, got {:?}",
        kinds(&report)
    );

    server.finish().await;
}

/// An Ed25519 signature that does not verify is the one thing countersigning
/// has to go on, so a row with a bad one gets nothing.
#[tokio::test]
async fn a_checkpoint_with_a_bad_signature_is_not_countersigned() {
    let Some(mut server) = TestServer::start().await else {
        return;
    };
    let creds = seeded_chain(&mut server).await;
    let cookie = session(&server, "verifier@example.com").await;

    strip_post_quantum_signatures(&server).await;

    // Still 128 hex characters, so it parses as a signature and fails as one.
    sqlx::query("UPDATE chain_signatures SET signature = repeat('0', 128) WHERE service_id = $1")
        .bind(creds.service_id)
        .execute(&server.pool)
        .await
        .expect("could not tamper");

    match server.countersign().await {
        server::countersign::Outcome::Done { rejected, .. } => {
            assert!(rejected > 0, "the forged checkpoint was not refused")
        }
        other => panic!("expected the countersigning to run, got {other:?}"),
    }

    let (unsigned,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM chain_signatures \
          WHERE service_id = $1 AND pq_signature IS NULL",
    )
    .bind(creds.service_id)
    .fetch_one(&server.pool)
    .await
    .expect("could not count");
    assert!(unsigned > 0, "a forged checkpoint was countersigned");

    let report = server
        .get_as(&format!("/verify/{}", creds.service_id), &cookie)
        .await
        .json();
    assert!(
        kinds(&report).contains(&"invalid_signature"),
        "expected the forged signature to be reported, got {:?}",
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
