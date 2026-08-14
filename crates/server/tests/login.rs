//! What an unauthenticated caller can spend at `/auth/login`.
//!
//! This is the one route that reads a body, runs Argon2 and writes to the audit
//! log without any credential at all. Every test here is about a bound holding
//! while an ordinary sign-in keeps working — a limiter that stops the attack
//! and also stops the product is not a fix.

mod harness;

use harness::{LoginLimits, TestServer};
use server::users::Role;

const LOGIN: &str = "/auth/login";
const PASSWORD: &str = "correct-horse-battery";

fn credentials(email: &str, password: &str) -> String {
    serde_json::json!({ "email": email, "password": password }).to_string()
}

/// The credential-stuffing case: guesses against one account run out.
///
/// Asserted on the stable code as well as the status, because `rate_limited` is
/// what a caller keys its retry behaviour on.
#[tokio::test]
async fn grinding_one_account_is_eventually_refused() {
    let Some(server) = TestServer::with_login_limits(LoginLimits {
        attempts_per_minute: 10,
        global_attempts_per_second: 1_000,
        max_concurrent: 8,
    })
    .await
    else {
        return;
    };

    server
        .seed_user("victim@acme.test", PASSWORD, Role::Viewer)
        .await;

    let mut refused = None;
    for _ in 0..40 {
        let response = server
            .post_json(LOGIN, &credentials("victim@acme.test", "wrong"))
            .await;
        if response.status == 429 {
            refused = Some(response);
            break;
        }
        assert_eq!(response.status, 401, "{}", response.body);
    }

    let refused = refused.expect("repeated guesses must eventually be refused");
    assert_eq!(refused.error_code(), "rate_limited");
    assert!(
        refused.retry_after.is_some(),
        "a refusal must say when to come back"
    );

    server.finish().await;
}

/// The regression that would matter most: a limiter that also locks out the
/// people it is protecting. A correct password inside the budget must work.
#[tokio::test]
async fn a_correct_password_still_signs_in() {
    let Some(server) = TestServer::with_login_limits(LoginLimits {
        attempts_per_minute: 10,
        global_attempts_per_second: 1_000,
        max_concurrent: 8,
    })
    .await
    else {
        return;
    };

    server
        .seed_user("real@acme.test", PASSWORD, Role::Viewer)
        .await;

    let response = server
        .post_json(LOGIN, &credentials("real@acme.test", PASSWORD))
        .await;

    assert_eq!(response.status, 200, "{}", response.body);
    assert_eq!(response.json()["email"], "real@acme.test");

    server.finish().await;
}

/// One account being ground down must not lock out everyone else — otherwise
/// the limiter is a denial of service with extra steps.
#[tokio::test]
async fn one_account_running_out_does_not_lock_out_another() {
    let Some(server) = TestServer::with_login_limits(LoginLimits {
        attempts_per_minute: 6,
        global_attempts_per_second: 1_000,
        max_concurrent: 8,
    })
    .await
    else {
        return;
    };

    server
        .seed_user("victim@acme.test", PASSWORD, Role::Viewer)
        .await;
    server
        .seed_user("bystander@acme.test", PASSWORD, Role::Viewer)
        .await;

    let mut refused = false;
    for _ in 0..40 {
        let response = server
            .post_json(LOGIN, &credentials("victim@acme.test", "wrong"))
            .await;
        if response.status == 429 {
            refused = true;
            break;
        }
    }
    assert!(refused, "the ground account must run out of budget");

    let response = server
        .post_json(LOGIN, &credentials("bystander@acme.test", PASSWORD))
        .await;
    assert_eq!(
        response.status, 200,
        "an untouched account must still sign in: {}",
        response.body
    );

    server.finish().await;
}

/// The case a per-email bucket cannot see by construction: a fresh address
/// every time. Only the global bucket catches this.
#[tokio::test]
async fn spraying_across_many_accounts_is_caught_globally() {
    let Some(server) = TestServer::with_login_limits(LoginLimits {
        attempts_per_minute: 1_000,
        global_attempts_per_second: 1,
        max_concurrent: 8,
    })
    .await
    else {
        return;
    };

    let mut refused = false;
    for i in 0..200 {
        let response = server
            .post_json(
                LOGIN,
                &credentials(&format!("nobody{i}@acme.test"), "wrong"),
            )
            .await;
        if response.status == 429 {
            refused = true;
            break;
        }
    }

    assert!(
        refused,
        "rotating the email must not buy unlimited password guesses"
    );

    server.finish().await;
}

/// The amplification the limiter exists to stop.
///
/// A failed login writes to `audit_log`, and that write takes a table-wide lock
/// because the log is a hash chain — so an unthrottled flood serialises every
/// audit write in the instance behind it. A refused attempt must therefore not
/// reach the audit path at all.
#[tokio::test]
async fn a_refused_attempt_writes_no_audit_entry() {
    let Some(server) = TestServer::with_login_limits(LoginLimits {
        attempts_per_minute: 10,
        global_attempts_per_second: 1_000,
        max_concurrent: 8,
    })
    .await
    else {
        return;
    };

    server
        .seed_user("victim@acme.test", PASSWORD, Role::Viewer)
        .await;

    // Spend the budget, and note where the audit log stood at the moment the
    // first refusal came back.
    let mut at_refusal = None;
    for _ in 0..40 {
        let response = server
            .post_json(LOGIN, &credentials("victim@acme.test", "wrong"))
            .await;
        if response.status == 429 {
            at_refusal = Some(server.audit_count().await);
            break;
        }
    }
    let at_refusal = at_refusal.expect("the budget must run out");

    for _ in 0..25 {
        let response = server
            .post_json(LOGIN, &credentials("victim@acme.test", "wrong"))
            .await;
        assert_eq!(response.status, 429, "{}", response.body);
    }

    assert_eq!(
        server.audit_count().await,
        at_refusal,
        "refused attempts must not append to the audit chain"
    );

    server.finish().await;
}

/// A body limit on the one route a stranger can post to.
///
/// Asserted on the status alone: this rejection is axum's own and comes back as
/// plain text rather than the error envelope, so `error_code()` would panic.
#[tokio::test]
async fn an_oversized_login_body_is_refused() {
    let Some(server) = TestServer::start().await else {
        return;
    };

    let huge = "x".repeat(server::MAX_LOGIN_BODY_BYTES + 1_024);
    let response = server
        .post_json(LOGIN, &credentials("a@acme.test", &huge))
        .await;

    assert_eq!(
        response.status, 413,
        "an oversized login body must be refused: {}",
        response.body
    );

    // And a normal one still goes through the same route.
    server
        .seed_user("a@acme.test", PASSWORD, Role::Viewer)
        .await;
    let ok = server
        .post_json(LOGIN, &credentials("a@acme.test", PASSWORD))
        .await;
    assert_eq!(ok.status, 200, "{}", ok.body);

    server.finish().await;
}

/// The seat cap under real concurrency, rather than by holding permits by hand.
///
/// This is the bound that actually keeps the server alive: whatever the buckets
/// allow, only so many password checks may run at once, because each one costs
/// ~19 MB and tens of milliseconds and holds a pool connection while it runs.
///
/// It also depends on `authenticate` yielding — the Argon2 work moved to
/// `spawn_blocking`, so these requests genuinely overlap instead of running to
/// completion one at a time on the executor thread.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_attempts_are_capped_by_the_seats() {
    let Some(server) = TestServer::with_login_limits(LoginLimits {
        attempts_per_minute: 10_000,
        global_attempts_per_second: 10_000,
        max_concurrent: 1,
    })
    .await
    else {
        return;
    };

    server
        .seed_user("busy@acme.test", PASSWORD, Role::Viewer)
        .await;

    // Distinct emails, so nothing here is the per-email bucket biting: the only
    // bound that can refuse these is the seat.
    let borrowed = &server;
    let attempts = (0..12).map(|i| {
        let email = format!("busy{i}@acme.test");
        async move {
            borrowed
                .post_json(LOGIN, &credentials(&email, "wrong"))
                .await
        }
    });

    let responses = futures_util::future::join_all(attempts).await;

    let refused = responses.iter().filter(|r| r.status == 429).count();
    assert!(
        refused > 0,
        "a single seat must refuse some of twelve concurrent attempts; \
         statuses were {:?}",
        responses.iter().map(|r| r.status).collect::<Vec<_>>()
    );

    // And the seats come back: once the burst is over, a real sign-in works.
    let ok = server
        .post_json(LOGIN, &credentials("busy@acme.test", PASSWORD))
        .await;
    assert_eq!(ok.status, 200, "{}", ok.body);

    server.finish().await;
}
