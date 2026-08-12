use crate::capabilities::Capabilities;
use crate::environment::Environment;
use crate::integrity::IntegrityStore;
use crate::signer_worker::SignerHandle;
use crate::signing::Signer_;
use axum::{
    Router,
    routing::{get, post},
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
}

pub fn app(state: ServerState) -> Router {
    Router::new()
        .route("/services/register", post(routes::services::register))
        .route(
            "/events",
            get(routes::query::list_events).post(routes::events::create),
        )
        .route("/events/batch", post(routes::events::create_batch))
        .route("/runs", get(routes::query::list_runs))
        // Declared before the parameterised route so "audit" is not captured
        // as a service id and rejected as an invalid uuid.
        .route("/verify/audit", get(routes::verify::verify_audit))
        .route("/verify/{service_id}", get(routes::verify::verify_service))
        .route("/auth/login", post(routes::auth::login))
        .route("/auth/logout", post(routes::auth::logout))
        .with_state(state)
}

pub mod admin;
pub mod audit;
pub mod auth;
pub mod capabilities;
pub mod chain;
pub mod db;
pub mod environment;
pub mod error;
pub mod integrity;
pub mod keys;
pub mod partitions;
pub mod routes;
pub mod sessions;
pub mod signer_worker;
pub mod signing;
pub mod users;
pub mod verify;
