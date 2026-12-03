use crate::capabilities::Capabilities;
use crate::embed_worker::EmbeddingRuntime;
use crate::environment::Environment;
use crate::integrity::IntegrityStore;
use crate::live::LiveHandle;
use crate::login::LoginGuard;
use crate::ratelimit::RateLimiter;
use crate::shutdown::Shutdown;
use crate::signer_worker::SignerHandle;
use crate::signing::Signer_;
use axum::{
    Router,
    extract::DefaultBodyLimit,
    routing::{delete, get, post, put},
};
use sqlx::PgPool;
use std::sync::Arc;

/// The ceiling on a batch of events.
///
/// This is what axum has been enforcing all along as its undeclared default;
/// naming it changes nothing about what is accepted and makes the number
/// reviewable. The clients aim well under it — `MAX_BATCH_BYTES` in
/// `raqeebah-core` caps a batch body at 1 MiB precisely because this was 2 —
/// so the margin absorbs JSON escaping, which can multiply a message of control
/// characters several times over.
pub const MAX_INGEST_BODY_BYTES: usize = 2 * 1024 * 1024;

/// Enough for a long email and a long passphrase, and nothing else.
///
/// `/auth/login` is the only unauthenticated route that reads a body, so it is
/// the one place a stranger chooses how much this process allocates.
pub const MAX_LOGIN_BODY_BYTES: usize = 4 * 1024;

/// `{}` — the body exists only because the signature has to cover something.
pub const MAX_WHOAMI_BODY_BYTES: usize = 1024;

/// Names, reasons and a search string, from an authenticated session.
pub const MAX_SESSION_BODY_BYTES: usize = 64 * 1024;

/// The backstop for anything added later without a limit of its own.
///
/// Deliberately small: a route that needs more says so, and a route that says
/// nothing gets the answer that cannot hurt.
pub const MAX_DEFAULT_BODY_BYTES: usize = 16 * 1024;

#[derive(Clone)]
pub struct ServerState {
    pub db: PgPool,
    pub config: Arc<Environment>,
    pub capabilities: Capabilities,
    pub signer: Arc<Signer_>,
    pub integrity: IntegrityStore,
    pub signer_worker: SignerHandle,
    pub live: LiveHandle,
    pub limits: RateLimiter<uuid::Uuid>,
    /// Bounds what an unauthenticated caller can spend on password verification.
    pub login: LoginGuard,
    pub shutdown: Shutdown,
    /// Present only when *every* precondition holds: pgvector installed, the
    /// tables in place, the deployed `tombstone_event` aware of the queue, the
    /// stored dimensions matching, and the model loaded.
    ///
    /// One value rather than a capability flag beside an optional model,
    /// because those are two gates over one feature and can disagree —
    /// producing either an enqueue with nothing draining it or a worker looping
    /// on a table that does not exist. `capabilities.vector` is set from this.
    pub embedding: Option<EmbeddingRuntime>,
}

pub fn app(state: ServerState) -> Router {
    Router::new()
        .route(
            "/projects",
            get(routes::projects::list)
                .post(routes::projects::create)
                .layer(DefaultBodyLimit::max(MAX_SESSION_BODY_BYTES)),
        )
        .route("/projects/{project_id}", delete(routes::projects::delete))
        .route(
            "/projects/{project_id}/services",
            get(routes::services::list),
        )
        .route("/analytics", get(routes::analytics::overview))
        .route("/live", get(routes::stream::live))
        .route("/audit", get(routes::audit::list))
        .route(
            "/services/register",
            post(routes::services::register).layer(DefaultBodyLimit::max(MAX_SESSION_BODY_BYTES)),
        )
        .route(
            "/services/whoami",
            post(routes::services::whoami).layer(DefaultBodyLimit::max(MAX_WHOAMI_BODY_BYTES)),
        )
        .route(
            "/services/{service_id}/revoke",
            post(routes::services::revoke).layer(DefaultBodyLimit::max(MAX_SESSION_BODY_BYTES)),
        )
        .route("/services/{service_id}", delete(routes::services::delete))
        .route(
            "/events",
            get(routes::query::list_events)
                .post(routes::events::create)
                .layer(DefaultBodyLimit::max(MAX_INGEST_BODY_BYTES)),
        )
        .route(
            "/events/batch",
            post(routes::events::create_batch).layer(DefaultBodyLimit::max(MAX_INGEST_BODY_BYTES)),
        )
        .route(
            "/events/similar",
            post(routes::similar::find_similar)
                .layer(DefaultBodyLimit::max(MAX_SESSION_BODY_BYTES)),
        )
        .route("/capabilities", get(routes::similar::capabilities))
        .route(
            "/events/{event_id}/tombstone",
            post(routes::tombstone::tombstone_event)
                .layer(DefaultBodyLimit::max(MAX_SESSION_BODY_BYTES)),
        )
        .route("/events/{event_id}", get(routes::query::get_event))
        .route("/runs", get(routes::query::list_runs))
        .route("/verify/audit", get(routes::verify::verify_audit))
        .route("/verify/{service_id}", get(routes::verify::verify_service))
        .route(
            "/auth/login",
            post(routes::auth::login).layer(DefaultBodyLimit::max(MAX_LOGIN_BODY_BYTES)),
        )
        .route("/auth/logout", post(routes::auth::logout))
        .route("/auth/me", get(routes::auth::me))
        .route(
            "/users",
            get(routes::users::list)
                .post(routes::users::create)
                .layer(DefaultBodyLimit::max(MAX_SESSION_BODY_BYTES)),
        )
        .route("/users/{user_id}", delete(routes::users::delete))
        .route(
            "/users/{user_id}/role",
            put(routes::users::update_role).layer(DefaultBodyLimit::max(MAX_SESSION_BODY_BYTES)),
        )
        .route(
            "/users/{user_id}/sessions",
            delete(routes::users::revoke_sessions),
        )
        .route(
            "/users/{user_id}/memberships",
            post(routes::users::add_membership)
                .layer(DefaultBodyLimit::max(MAX_SESSION_BODY_BYTES)),
        )
        .route(
            "/users/{user_id}/memberships/{project_id}",
            delete(routes::users::remove_membership),
        )
        // Applied last, so it sits outermost and every route above overrides it
        // with its own. A route that never declares one lands here rather than
        // on axum's undeclared 2 MiB.
        .layer(DefaultBodyLimit::max(MAX_DEFAULT_BODY_BYTES))
        .with_state(state)
}

pub mod audit;
pub mod auth;
pub mod capabilities;
pub mod chain;
pub mod countersign;
pub mod db;
pub mod embed_worker;
pub mod embedder;
pub mod environment;
pub mod error;
pub mod integrity;
pub mod keys;
pub mod live;
pub mod login;
pub mod partitions;
pub mod ratelimit;
pub mod repair;
pub mod routes;
pub mod sessions;
pub mod shutdown;
pub mod signer_worker;
pub mod signing;
pub mod users;
pub mod verify;
