//! Field-scoped search, and looking an event up by its id.
//!
//! The tests worth having here are the ones where a mistake is invisible. An OR
//! group that has lost its parentheses returns *more* results, not fewer, so
//! every ordinary "does search work" assertion still passes while the project
//! scope is gone. That case is
//! `the_or_group_cannot_escape_the_project_scope`, and it is the reason this
//! file exists.

mod harness;

use harness::{TestServer, batch, run_id};
use serde_json::{Value, json};

/// Percent-encodes everything outside the unreserved set.
///
/// A metadata filter carries `{`, `}` and `"`, none of which are legal in a URI
/// — `Uri::from_str` rejects the request before any handler sees it, which
/// would look like a search bug rather than a malformed test.
fn encode(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// An event carrying metadata, which the shared `event()` helper always leaves empty.
fn with_metadata(run: &str, key: &str, message: &str, metadata: Value) -> Value {
    json!({
        "idempotency_key": key,
        "run_id": run,
        "status": "log",
        "message": message,
        "metadata": metadata,
        "timestamp": chrono::Utc::now().to_rfc3339(),
    })
}

/// An event whose sender timestamp is set explicitly rather than to now.
fn dated(
    run: &str,
    key: &str,
    message: &str,
    timestamp: chrono::DateTime<chrono::Utc>,
) -> Value {
    json!({
        "idempotency_key": key,
        "run_id": run,
        "status": "log",
        "message": message,
        "metadata": {},
        "timestamp": timestamp.to_rfc3339(),
    })
}

fn messages(page: &Value) -> Vec<String> {
    page["events"]
        .as_array()
        .expect("events array")
        .iter()
        .filter_map(|e| e["message"].as_str())
        .map(str::to_string)
        .collect()
}

/// The whole point of the field selector: one term, several columns, OR'd.
///
/// Two events that have nothing in common except that the search term appears
/// in a different column of each — the message of one, the run id of the other.
/// Under the old AND'd filters no single query could return both.
#[tokio::test]
async fn fields_are_ored_not_anded() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;

    // A run id that is also a word, so one term can reach both columns. In words
    // mode the run id is matched by equality, which is what makes this exact.
    let matching_run = "reconcile";
    let other_run = run_id();

    let response = server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![
                json!({
                    "idempotency_key": "by-message",
                    "run_id": other_run,
                    "status": "log",
                    "message": "reconcile step finished",
                    "metadata": {},
                    "timestamp": chrono::Utc::now().to_rfc3339(),
                }),
                json!({
                    "idempotency_key": "by-run",
                    "run_id": matching_run,
                    "status": "log",
                    "message": "nothing relevant here",
                    "metadata": {},
                    "timestamp": chrono::Utc::now().to_rfc3339(),
                }),
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);

    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

    let page = server
        .get_as(
            &format!(
                "/events?project_id={}&search=reconcile&fields=message&fields=run_id",
                creds.project_id
            ),
            &cookie,
        )
        .await;
    assert_eq!(page.status, 200, "{}", page.body);
    let found = messages(&page.json());

    assert!(
        found.contains(&"reconcile step finished".to_string()),
        "the message match is missing: {found:?}"
    );
    assert!(
        found.contains(&"nothing relevant here".to_string()),
        "the run id match is missing, so the fields were ANDed: {found:?}"
    );

    server.finish().await;
}

/// Substring mode across several fields, on a server that actually has pg_trgm.
#[tokio::test]
async fn substring_mode_matches_inside_words_across_fields() {
    let Some(server) = TestServer::with_trigram().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;

    let response = server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![
                json!({
                    "idempotency_key": "by-message",
                    "run_id": run_id(),
                    "status": "log",
                    "message": "unreconciled ledger entry",
                    "metadata": {},
                    "timestamp": chrono::Utc::now().to_rfc3339(),
                }),
                json!({
                    "idempotency_key": "by-run",
                    "run_id": "nightly-reconcile-42",
                    "status": "log",
                    "message": "nothing relevant here",
                    "metadata": {},
                    "timestamp": chrono::Utc::now().to_rfc3339(),
                }),
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);

    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

    let page = server
        .get_as(
            &format!(
                "/events?project_id={}&search=reconcile&fields=message&fields=run_id&mode=substring",
                creds.project_id
            ),
            &cookie,
        )
        .await;
    assert_eq!(page.status, 200, "{}", page.body);
    let found = messages(&page.json());

    assert!(
        found.contains(&"unreconciled ledger entry".to_string()),
        "substring should match inside a word: {found:?}"
    );
    assert!(
        found.contains(&"nothing relevant here".to_string()),
        "substring should match inside a run id: {found:?}"
    );

    server.finish().await;
}

/// Substring search over the message is refused where pg_trgm is absent, rather
/// than run unindexed.
#[tokio::test]
async fn substring_over_the_message_is_refused_without_trigram() {
    // `start` leaves capabilities at their default, which is what a deployment
    // without the extension looks like.
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;
    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

    let refused = server
        .get_as(
            &format!(
                "/events?project_id={}&search=payment&fields=message&mode=substring",
                creds.project_id
            ),
            &cookie,
        )
        .await;
    assert_eq!(refused.status, 501, "{}", refused.body);

    // The other fields have no trigram index either way, so a substring search
    // that does not touch the message is still answered rather than refused.
    let allowed = server
        .get_as(
            &format!(
                "/events?project_id={}&search=payment&fields=run_id&mode=substring",
                creds.project_id
            ),
            &cookie,
        )
        .await;
    assert_eq!(allowed.status, 200, "{}", allowed.body);

    server.finish().await;
}

/// The one that matters.
///
/// `push_search_group` wraps its terms in parentheses because the surrounding
/// clause is `WHERE s.project_id = $1 AND …`. Without them the SQL binds as
/// `(project AND first_term) OR second_term`, and the second term matches every
/// row in the database regardless of who owns it. Every other test in this file
/// still passes when that happens.
#[tokio::test]
async fn the_or_group_cannot_escape_the_project_scope() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let mine = server.seed_service("acme", "billing").await;
    let theirs = server.seed_service("globex", "billing").await;

    let ours = server
        .post_signed(
            "/events/batch",
            &mine,
            &batch(vec![json!({
                "idempotency_key": "ours",
                "run_id": run_id(),
                "status": "log",
                "message": "shared secret term",
                "metadata": {},
                "timestamp": chrono::Utc::now().to_rfc3339(),
            })]),
        )
        .await;
    assert_eq!(ours.status, 200, "{}", ours.body);

    let foreign = server
        .post_signed(
            "/events/batch",
            &theirs,
            &batch(vec![json!({
                "idempotency_key": "theirs",
                "run_id": run_id(),
                "status": "log",
                "message": "shared secret term",
                "metadata": {},
                "timestamp": chrono::Utc::now().to_rfc3339(),
            })]),
        )
        .await;
    assert_eq!(foreign.status, 200, "{}", foreign.body);

    // An admin, who is authorised for both projects. The scoping under test is
    // the SQL's, not the authorisation check's — this must hold even for a
    // caller who could have legitimately asked for the other project.
    let cookie = server
        .seed_session("admin@example.com", server::users::Role::Admin)
        .await;

    let page = server
        .get_as(
            &format!(
                "/events?project_id={}&search=secret&fields=message&fields=run_id&fields=metadata",
                mine.project_id
            ),
            &cookie,
        )
        .await;
    assert_eq!(page.status, 200, "{}", page.body);
    let page = page.json();

    let events = page["events"].as_array().expect("events array");
    assert!(!events.is_empty(), "our own event should have matched");
    for event in events {
        let service = event["service_id"].as_str().unwrap();
        assert_eq!(
            service,
            mine.service_id.to_string(),
            "an event from another project leaked through the OR group: {event}"
        );
    }

    server.finish().await;
}

/// An id search is a search, so the default thirty-day window still applies to it.
///
/// This is the asymmetry with `GET /events/{id}`, which applies no window at
/// all, and it is surprising enough to pin.
#[tokio::test]
async fn an_id_search_still_respects_the_default_window() {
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
            &batch(vec![dated(&run, "old", "an old line", old)]),
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);

    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

    // Widen the window to learn the id in the first place.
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
    let id = widened["events"][0]["id"].as_str().unwrap().to_string();

    let default_window = server
        .get_as(
            &format!(
                "/events?project_id={}&search={}&fields=id",
                creds.project_id, id
            ),
            &cookie,
        )
        .await
        .json();
    assert!(
        default_window["events"].as_array().unwrap().is_empty(),
        "the 30-day default should apply to an id search too: {default_window}"
    );

    // The same search, given the window, finds it.
    let widened_search = server
        .get_as(
            &format!(
                "/events?project_id={}&search={}&fields=id&from={}",
                creds.project_id,
                id,
                encode(&(now - chrono::Duration::days(90)).to_rfc3339())
            ),
            &cookie,
        )
        .await
        .json();
    assert_eq!(
        widened_search["events"].as_array().unwrap().len(),
        1,
        "{widened_search}"
    );

    server.finish().await;
}

/// `GET /events/{id}` applies no time window, deliberately.
///
/// A permalink has to resolve for exactly the old events someone bothered to
/// bookmark, which is the case the dashboard's previous 500-row scan failed.
#[tokio::test]
async fn a_lookup_by_id_ignores_the_window() {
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
            &batch(vec![dated(&run, "old", "an old line", old)]),
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);

    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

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
    let id = widened["events"][0]["id"].as_str().unwrap().to_string();

    let looked_up = server
        .get_as(
            &format!("/events/{}?project_id={}", id, creds.project_id),
            &cookie,
        )
        .await;
    assert_eq!(looked_up.status, 200, "{}", looked_up.body);
    assert_eq!(looked_up.json()["message"], "an old line");

    server.finish().await;
}

/// A term that is not a UUID cannot match an id, and if the id is the only field
/// selected there is nothing left to ask — so the request is refused rather than
/// answered with a silent zero.
#[tokio::test]
async fn a_malformed_uuid_with_only_the_id_field_is_a_400() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;
    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

    let response = server
        .get_as(
            &format!(
                "/events?project_id={}&search=not-a-uuid&fields=id",
                creds.project_id
            ),
            &cookie,
        )
        .await;

    assert_eq!(response.status, 400, "{}", response.body);

    server.finish().await;
}

/// The same term alongside a field that *can* match it searches that field
/// rather than failing the request. Per-field skip, not per-request failure.
#[tokio::test]
async fn a_malformed_uuid_alongside_message_still_searches_the_message() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;

    let response = server
        .post_signed(
            "/events/batch",
            &creds,
            &batch(vec![json!({
                "idempotency_key": "one",
                "run_id": run_id(),
                "status": "log",
                "message": "checkout failed for order 991",
                "metadata": {},
                "timestamp": chrono::Utc::now().to_rfc3339(),
            })]),
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);

    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

    let page = server
        .get_as(
            &format!(
                "/events?project_id={}&search=checkout&fields=id&fields=message",
                creds.project_id
            ),
            &cookie,
        )
        .await;
    assert_eq!(page.status, 200, "{}", page.body);

    let found = messages(&page.json());
    assert!(
        found.contains(&"checkout failed for order 991".to_string()),
        "the message should still have been searched: {found:?}"
    );

    server.finish().await;
}

/// A JSON object typed into the metadata field is a containment filter — the
/// same indexed, exact behaviour the separate `metadata` parameter had.
#[tokio::test]
async fn a_json_object_in_the_metadata_field_matches_by_containment() {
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
                with_metadata(&run, "hit", "wanted", json!({"customer_id": "123"})),
                with_metadata(&run, "miss", "unwanted", json!({"customer_id": "456"})),
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);

    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

    let page = server
        .get_as(
            &format!(
                "/events?project_id={}&search={}&fields=metadata",
                creds.project_id,
                encode(r#"{"customer_id":"123"}"#)
            ),
            &cookie,
        )
        .await;
    assert_eq!(page.status, 200, "{}", page.body);

    let found = messages(&page.json());
    assert_eq!(found, vec!["wanted".to_string()], "{found:?}");

    server.finish().await;
}

/// Anything that is not a JSON object falls back to matching the serialised
/// document as text.
#[tokio::test]
async fn a_bare_string_in_the_metadata_field_matches_as_text() {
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
                with_metadata(&run, "hit", "wanted", json!({"region": "eu-west-1"})),
                with_metadata(&run, "miss", "unwanted", json!({"region": "us-east-1"})),
            ]),
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);

    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

    let page = server
        .get_as(
            &format!(
                "/events?project_id={}&search={}&fields=metadata",
                creds.project_id,
                encode("eu-west")
            ),
            &cookie,
        )
        .await;
    assert_eq!(page.status, 200, "{}", page.body);

    let found = messages(&page.json());
    assert_eq!(found, vec!["wanted".to_string()], "{found:?}");

    server.finish().await;
}

/// The minimum length applies to the shared term whatever fields are selected,
/// including an id prefix — which is the case where a short input is plausible
/// and also the case where it is least selective.
#[tokio::test]
async fn a_search_shorter_than_the_minimum_is_refused() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;
    let cookie = server
        .seed_session("viewer@example.com", server::users::Role::Admin)
        .await;

    let response = server
        .get_as(
            &format!(
                "/events?project_id={}&search=ab&fields=id&mode=substring",
                creds.project_id
            ),
            &cookie,
        )
        .await;

    assert_eq!(response.status, 400, "{}", response.body);

    server.finish().await;
}
