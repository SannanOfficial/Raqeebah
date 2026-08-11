use crate::capabilities::Capabilities;
use crate::environment::Environment;
use crate::integrity::IntegrityStore;
use crate::signing::Signer_;
use axum::{Json, Router, extract::Path, routing::get};
use serde::Serialize;
use sqlx::PgPool;
use std::sync::Arc;

#[derive(Serialize)]
struct Testing {
    message: String,
}

#[derive(Clone)]
pub struct ServerState {
    pub db: PgPool,
    pub config: Arc<Environment>,
    pub capabilities: Capabilities,
    pub signer: Arc<Signer_>,
    pub integrity: IntegrityStore,
}

async fn root() -> &'static str {
    "Testing"
}

async fn test(Path(title): Path<String>) -> Json<Testing> {
    Json(Testing {
        message: format!("Testing, {title}"),
    })
}

pub fn app(state: ServerState) -> Router {
    Router::new()
        .route("/", get(root))
        .route("/hello/{title}", get(test))
        .with_state(state)
}

pub mod capabilities;
pub mod db;
pub mod environment;
pub mod error;
pub mod integrity;
pub mod partitions;
pub mod signing;
