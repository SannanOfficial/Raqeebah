use crate::capabilities::Capabilities;
use crate::environment::Environment;
use crate::integrity::IntegrityStore;
use crate::live::LiveHandle;
use crate::ratelimit::RateLimiter;
use crate::shutdown::Shutdown;
use crate::signer_worker::SignerHandle;
use crate::signing::Signer_;
use axum::{
    Router,
    routing::{delete, get, post, put},
};
use sqlx::PgPool;
use std::sync::Arc;

#[derive(Clone)]
pub struct ServerState {
    pub db: PgPool,
    pub config: Arc<Environment>,
    pub capabilities: Capabilities,
    pub signer: Arc<Signer_>,
    pub integrity: IntegrityStore,
    pub signer_worker: SignerHandle,
    pub live: LiveHandle,
    pub limits: RateLimiter,
    pub shutdown: Shutdown,
}

pub fn app(state: ServerState) -> Router {
    Router::new()
        .route(
            "/projects",
            get(routes::projects::list).post(routes::projects::create),
        )
        .route("/projects/{project_id}", delete(routes::projects::delete))
        .route(
            "/projects/{project_id}/services",
            get(routes::services::list),
        )
        .route("/analytics", get(routes::analytics::overview))
        .route("/live", get(routes::stream::live))
        .route("/audit", get(routes::audit::list))
        .route("/services/register", post(routes::services::register))
        .route("/services/whoami", post(routes::services::whoami))
        .route(
            "/services/{service_id}/revoke",
            post(routes::services::revoke),
        )
        .route("/services/{service_id}", delete(routes::services::delete))
        .route(
            "/events",
            get(routes::query::list_events).post(routes::events::create),
        )
        .route("/events/batch", post(routes::events::create_batch))
        .route(
            "/events/{event_id}/tombstone",
            post(routes::tombstone::tombstone_event),
        )
        .route("/runs", get(routes::query::list_runs))
        .route("/verify/audit", get(routes::verify::verify_audit))
        .route("/verify/{service_id}", get(routes::verify::verify_service))
        .route("/auth/login", post(routes::auth::login))
        .route("/auth/logout", post(routes::auth::logout))
        .route("/auth/me", get(routes::auth::me))
        .route(
            "/users",
            get(routes::users::list).post(routes::users::create),
        )
        .route("/users/{user_id}", delete(routes::users::delete))
        .route("/users/{user_id}/role", put(routes::users::update_role))
        .route(
            "/users/{user_id}/sessions",
            delete(routes::users::revoke_sessions),
        )
        .route(
            "/users/{user_id}/memberships",
            post(routes::users::add_membership),
        )
        .route(
            "/users/{user_id}/memberships/{project_id}",
            delete(routes::users::remove_membership),
        )
        .with_state(state)
}

pub mod audit;
pub mod auth;
pub mod capabilities;
pub mod chain;
pub mod db;
pub mod environment;
pub mod error;
pub mod integrity;
pub mod keys;
pub mod live;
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
