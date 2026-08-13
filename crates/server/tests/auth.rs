//! The HMAC boundary.
//!
//! Driven against `POST /services/whoami`, which is the cheapest authenticated
//! route in the product: one indexed `SELECT`, no chain write, no rate limiter.
//! Every case asserts the machine-readable code as well as the status, because
//! that string — not the status — is what the CLI's retry classification keys
//! on, and what decides whether a sender buffers or gives up.

mod harness;

use harness::TestServer;
use uuid::Uuid;

const WHOAMI: &str = "/services/whoami";

/// The request body `whoami` expects: an object, and nothing in it.
const EMPTY: &str = "{}";

#[tokio::test]
async fn a_correctly_signed_request_is_accepted() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;

    let response = server.post_signed(WHOAMI, &creds, EMPTY).await;

    assert_eq!(response.status, 200, "{}", response.body);
    let body = response.json();
    assert_eq!(body["project_name"], "acme");
    assert_eq!(body["process_name"], "billing");
    assert_eq!(body["service_id"], creds.service_id.to_string());

    server.finish().await;
}

#[tokio::test]
async fn a_request_without_a_signature_is_unauthenticated() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;

    let response = server
        .send(
            axum::http::Request::builder()
                .method("POST")
                .uri(WHOAMI)
                .header("x-service-id", creds.service_id.to_string())
                .header("x-timestamp", chrono::Utc::now().timestamp().to_string())
                .body(axum::body::Body::from(EMPTY))
                .unwrap(),
        )
        .await;

    assert_eq!(response.status, 401);
    assert_eq!(response.error_code(), "unauthenticated");

    server.finish().await;
}

#[tokio::test]
async fn a_signature_made_with_the_wrong_key_is_refused() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;

    let response = server
        .post_raw(
            WHOAMI,
            creds.service_id,
            chrono::Utc::now().timestamp(),
            "not the right key",
            EMPTY,
            EMPTY,
        )
        .await;

    assert_eq!(response.status, 401);
    assert_eq!(response.error_code(), "bad_signature");

    server.finish().await;
}

/// The property the whole scheme rests on: a signature is over the exact bytes
/// sent, so altering the body in flight must not survive.
#[tokio::test]
async fn a_body_altered_after_signing_is_refused() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;

    let response = server
        .post_raw(
            WHOAMI,
            creds.service_id,
            chrono::Utc::now().timestamp(),
            &creds.hmac_key,
            EMPTY,
            r#"{"injected":true}"#,
        )
        .await;

    assert_eq!(response.status, 401);
    assert_eq!(response.error_code(), "bad_signature");

    server.finish().await;
}

/// The replay window is 60 seconds into the past and 5 into the future. Both
/// edges matter: too generous and a captured request stays usable, too tight
/// and ordinary clock skew breaks honest senders.
#[tokio::test]
async fn a_timestamp_outside_the_window_is_refused() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;
    let now = chrono::Utc::now().timestamp();

    for (label, timestamp) in [("stale", now - 120), ("ahead", now + 30)] {
        let response = server
            .post_raw(
                WHOAMI,
                creds.service_id,
                timestamp,
                &creds.hmac_key,
                EMPTY,
                EMPTY,
            )
            .await;

        assert_eq!(response.status, 401, "{label}: {}", response.body);
        assert_eq!(response.error_code(), "stale_timestamp", "{label}");
    }

    // And a timestamp just inside the window still works, so the check is not
    // simply refusing everything.
    let response = server
        .post_raw(
            WHOAMI,
            creds.service_id,
            now - 30,
            &creds.hmac_key,
            EMPTY,
            EMPTY,
        )
        .await;
    assert_eq!(response.status, 200, "{}", response.body);

    server.finish().await;
}

#[tokio::test]
async fn an_unknown_service_is_refused() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;

    let response = server
        .post_raw(
            WHOAMI,
            Uuid::new_v4(),
            chrono::Utc::now().timestamp(),
            &creds.hmac_key,
            EMPTY,
            EMPTY,
        )
        .await;

    assert_eq!(response.status, 401);
    assert_eq!(response.error_code(), "invalid_api_key");

    server.finish().await;
}

/// Revocation has to bite on the very next request — there is no cache to
/// expire, and that is the promise the dashboard makes when someone revokes a
/// key they believe is compromised.
#[tokio::test]
async fn a_revoked_service_is_refused_immediately() {
    let Some(server) = TestServer::start().await else {
        return;
    };
    let creds = server.seed_service("acme", "billing").await;

    assert_eq!(server.post_signed(WHOAMI, &creds, EMPTY).await.status, 200);

    sqlx::query("UPDATE services SET revoked = true WHERE id = $1")
        .bind(creds.service_id)
        .execute(&server.pool)
        .await
        .expect("could not revoke the service");

    let response = server.post_signed(WHOAMI, &creds, EMPTY).await;
    assert_eq!(response.status, 403);
    assert_eq!(response.error_code(), "service_revoked");

    server.finish().await;
}
