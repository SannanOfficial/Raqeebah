//! Query defaults that are easy to trip over.

mod harness;

use harness::{TestServer, batch, run_id};
use serde_json::json;

/// Percent-encodes the characters an RFC 3339 timestamp brings to a query
/// string. Hand-rolled because there is no URL-encoding dependency, and this
/// needs to cover exactly three characters.
fn encode(value: &str) -> String {
    value
        .replace('%', "%25")
        .replace('+', "%2B")
        .replace(':', "%3A")
}

/// An event whose timestamp is set explicitly, rather than to now.
fn dated(
    run: &str,
    key: &str,
    message: &str,
    timestamp: chrono::DateTime<chrono::Utc>,
) -> serde_json::Value {
    json!({
        "idempotency_key": key,
        "run_id": run,
        "status": "log",
        "message": message,
        "metadata": {},
        "timestamp": timestamp.to_rfc3339(),
    })
}

/// `list_events` defaults `from` to thirty days ago, so an event written with
/// an older sender timestamp is accepted, stored, and then invisible unless the
/// caller asks for it.
///
/// That is a defensible default and a confusing one, and it is the most likely
/// cause of a future "my events are missing" report — so it is pinned here
/// rather than rediscovered.
#[tokio::test]
async fn the_default_window_hides_events_older_than_thirty_days() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;
    let run = run_id();

    let now = chrono::Utc::now();
    let old = now - chrono::Duration::days(45);

    let response = server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![
                dated(&run, "recent", "recent line", now),
                dated(&run, "old", "old line", old),
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);

    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

    let default_window = server
        .get_as(&format!("/events?project_id={}", creds.project_id), &cookie)
        .await
        .json();
    let messages: Vec<&str> = default_window["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["message"].as_str())
        .collect();

    assert!(messages.contains(&"recent line"));
    assert!(
        !messages.contains(&"old line"),
        "the 30-day default should have hidden the old event: {messages:?}"
    );

    // It is stored, not lost — asking for it explicitly finds it.
    //
    // The timestamp is percent-encoded by hand: an RFC 3339 value carries `:`
    // and may carry `+`, and a bare `+` in a query string is read as a space,
    // which the extractor rejects rather than misparsing.
    let widened = server
        .get_as(
            &format!(
                "/events?project_id={}&from={}",
                creds.project_id,
                encode(&(now - chrono::Duration::days(90)).to_rfc3339())
            ),
            &cookie,
        )
        .await
        .json();
    let widened_messages: Vec<&str> = widened["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["message"].as_str())
        .collect();

    assert!(
        widened_messages.contains(&"old line"),
        "widening the window should reveal it: {widened_messages:?}"
    );

    server.finish().await;
}

/// A viewer with no membership must not be able to tell "this project is not
/// yours" from "there is no such project" — the server deliberately answers
/// both with 404, and the dashboard is built on that.
#[tokio::test]
async fn a_project_you_cannot_see_is_indistinguishable_from_one_that_does_not_exist() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;

    let cookie = server
        .seed_session("outsider@example.com", server::users::Role::Viewer)
        .await;

    let real = server
        .get_as(&format!("/events?project_id={}", creds.project_id), &cookie)
        .await;
    let imaginary = server
        .get_as(
            &format!("/events?project_id={}", uuid::Uuid::new_v4()),
            &cookie,
        )
        .await;

    assert_eq!(real.status, 404, "{}", real.body);
    assert_eq!(imaginary.status, 404, "{}", imaginary.body);
    assert_eq!(
        real.error_code(),
        imaginary.error_code(),
        "the two answers must be indistinguishable"
    );

    server.finish().await;
}
