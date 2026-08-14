//! Admission control and the lifecycle statuses.
//!
//! Both of these are recent, and both were previously asserted only indirectly:
//! the rate limiter by driving it by hand, and the `finished` outcome by
//! checking that a SQL *string* contained two literals in the right order —
//! which says nothing about what Postgres does with it.

mod harness;

use harness::{TestServer, batch, event, run_id};

/// Enough burst for one maximal batch, and a rate slow enough that a second
/// batch cannot be funded by refill.
const TIGHT_RATE: u32 = 1;
const TIGHT_BURST: u32 = 1_000;

#[tokio::test]
async fn a_batch_beyond_the_burst_is_refused_with_a_usable_hint() {
    let Some(server) = TestServer::with_limits(TIGHT_RATE, TIGHT_BURST).await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;

    let full_batch = |tag: &str| {
        let run = run_id();
        batch(
            (0..1000)
                .map(|i| event(&run, &format!("{tag}-{i}"), "log", Some("x")))
                .collect(),
        )
    };

    let first = server
        .post_signed("/events/batch", &creds, &full_batch("a"))
        .await;
    assert_eq!(first.status, 200, "{}", first.body);

    let second = server
        .post_signed("/events/batch", &creds, &full_batch("b"))
        .await;

    assert_eq!(second.status, 429, "{}", second.body);
    assert_eq!(second.error_code(), "rate_limited");

    // A hint of zero would invite an instant retry, which is the opposite of
    // what a refusal is asking for.
    let hint: u64 = second
        .retry_after
        .as_deref()
        .expect("a 429 must carry Retry-After")
        .parse()
        .expect("Retry-After must be whole seconds");
    assert!(hint >= 1, "Retry-After was {hint}");

    server.finish().await;
}

/// The budget is per service. A shared bucket would mean one noisy sender could
/// silence every other service on the server, which is a far worse failure than
/// the one the limiter exists to prevent.
#[tokio::test]
async fn one_throttled_service_does_not_affect_another() {
    let Some(server) = TestServer::with_limits(TIGHT_RATE, TIGHT_BURST).await else {
        return;
    };
    let noisy = server.seed_service("acme", "noisy").await;
    let quiet = server.seed_service("acme", "quiet").await;

    let full_batch = |tag: &str| {
        let run = run_id();
        batch(
            (0..1000)
                .map(|i| event(&run, &format!("{tag}-{i}"), "log", Some("x")))
                .collect(),
        )
    };

    assert_eq!(
        server
            .post_signed("/events/batch", &noisy, &full_batch("a"))
            .await
            .status,
        200
    );
    assert_eq!(
        server
            .post_signed("/events/batch", &noisy, &full_batch("b"))
            .await
            .status,
        429,
        "the noisy service should be out of budget"
    );

    let response = server
        .post_signed("/events/batch", &quiet, &full_batch("c"))
        .await;
    assert_eq!(
        response.status, 200,
        "a different service must have its own budget: {}",
        response.body
    );

    server.finish().await;
}

/// `finished` is the status a wrapper reports when a process ended and it
/// cannot honestly say whether that was a success. This is the test that it
/// survives the trip through Postgres and comes back as a run outcome.
#[tokio::test]
async fn a_finished_run_reports_the_finished_outcome() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    let response = server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![
                event(&run, "k1", "init", None),
                event(&run, "k2", "finished", None),
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);

    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;
    let runs = server
        .get_as(&format!("/runs?project_id={}", creds.project_id), &cookie)
        .await
        .json();

    let outcome = runs["runs"]
        .as_array()
        .and_then(|r| r.iter().find(|r| r["run_id"] == run))
        .map(|r| r["outcome"].clone())
        .unwrap_or_else(|| panic!("the run is missing from {runs}"));

    assert_eq!(outcome, "finished");

    server.finish().await;
}

/// A run carrying both is a contradiction — an SDK asserted success and
/// something else saw a non-zero exit. It must not resolve to the reassuring
/// answer, and this is the only test that runs that precedence through the
/// database rather than reading it off a SQL string.
#[tokio::test]
async fn finished_outranks_success_for_the_same_run() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    let response = server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![
                event(&run, "k1", "init", None),
                event(&run, "k2", "success", None),
                event(&run, "k3", "finished", None),
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);

    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;
    let runs = server
        .get_as(&format!("/runs?project_id={}", creds.project_id), &cookie)
        .await
        .json();

    let outcome = runs["runs"]
        .as_array()
        .and_then(|r| r.iter().find(|r| r["run_id"] == run))
        .map(|r| r["outcome"].clone())
        .unwrap_or_else(|| panic!("the run is missing from {runs}"));

    assert_eq!(
        outcome, "finished",
        "a contradictory run must not read as succeeded"
    );

    server.finish().await;
}

/// `finished` also has to be a status the query layer will accept as a filter.
/// Widening the union without widening the validator is a silent way to make a
/// dashboard filter return nothing.
#[tokio::test]
async fn finished_is_accepted_as_a_status_filter() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![event(&run, "k1", "finished", None)]),
        )
        .await;

    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;
    let response = server
        .get_as(
            &format!("/events?project_id={}&status=finished", creds.project_id),
            &cookie,
        )
        .await;

    assert_eq!(response.status, 200, "{}", response.body);
    let events = response.json();
    assert_eq!(
        events["events"].as_array().map(Vec::len),
        Some(1),
        "filtering by finished should find the event: {events}"
    );

    server.finish().await;
}

#[tokio::test]
async fn the_batch_size_limits_are_enforced() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    let empty = server
        .post_signed("/events/batch", &creds, &batch(vec![]))
        .await;
    assert_eq!(empty.status, 400);
    assert_eq!(empty.error_code(), "bad_request");

    let oversized = batch(
        (0..1001)
            .map(|i| event(&run, &format!("k{i}"), "log", Some("x")))
            .collect(),
    );
    let response = server
        .post_signed("/events/batch", &creds, &oversized)
        .await;
    assert_eq!(response.status, 400);
    assert_eq!(response.error_code(), "bad_request");

    server.finish().await;
}

/// An unknown status must be refused rather than stored, because the CHECK
/// constraint would otherwise turn a client's typo into a 500.
#[tokio::test]
async fn an_unknown_status_is_a_client_error_not_a_crash() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    let response = server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![event(&run, "k1", "completed", None)]),
        )
        .await;

    assert_eq!(response.status, 400, "{}", response.body);
    assert_eq!(response.error_code(), "bad_request");

    server.finish().await;
}

/// The explicit body limit, from both sides.
///
/// The number matters: `MAX_INGEST_BODY_BYTES` names what axum had been
/// enforcing as its undeclared default, so this must not have narrowed what a
/// real client can send. `raqeebah-core` packs a batch to at most 1 MiB
/// precisely because the ceiling here is 2, and a batch at that size is what
/// the CLI and the SDK actually put on the wire — so it has to be accepted.
#[tokio::test]
async fn a_maximal_real_batch_is_accepted_and_an_oversized_body_is_not() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;

    // ~1 MiB across 100 events, which is exactly the shape the clients send:
    // `MAX_BATCH_EVENTS` of them, packed to `MAX_BATCH_BYTES`.
    let run = run_id();
    let filler = "y".repeat(10 * 1024);
    let realistic = batch(
        (0..100)
            .map(|i| event(&run, &format!("k{i}"), "log", Some(&filler)))
            .collect(),
    );
    assert!(
        realistic.len() > 1_000_000 && realistic.len() < server::MAX_INGEST_BODY_BYTES,
        "the fixture should sit near a real maximal batch, not past the limit: {} bytes",
        realistic.len()
    );

    let accepted = server
        .post_signed("/events/batch", &creds, &realistic)
        .await;
    assert_eq!(accepted.status, 200, "{}", accepted.body);
    assert_eq!(accepted.json()["inserted"], 100);

    // Past the ceiling, the request is refused before any of it is buffered.
    //
    // `bad_request`, not `payload_too_large`, and that is load-bearing rather
    // than an oversight: `AuthenticatedService` flattens the length rejection
    // into the error envelope on purpose. `classify` in `raqeebah-core` maps
    // `bad_request` to `Malformed`, so the sender bisects the batch, isolates
    // the offending event and drops it. Any code it did not recognise would
    // classify as retryable, and an oversized event would be resent forever
    // while everything behind it waited.
    let run = run_id();
    let oversized = batch(
        (0..300)
            .map(|i| event(&run, &format!("k{i}"), "log", Some(&filler)))
            .collect(),
    );
    assert!(oversized.len() > server::MAX_INGEST_BODY_BYTES);

    let refused = server
        .post_signed("/events/batch", &creds, &oversized)
        .await;
    assert_eq!(refused.status, 400, "{}", refused.body);
    assert_eq!(refused.error_code(), "bad_request");

    server.finish().await;
}
