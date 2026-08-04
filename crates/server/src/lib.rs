use axum::{extract::Path, routing::get, Json, Router};
use serde::Serialize;

#[derive(Serialize)]
struct Testing {
    message: String,
}

async fn root() -> &'static str {
    "Testing"
}

async fn test(Path(title): Path<String>) -> Json<Testing> {
    Json(Testing {
        message: format!("Testing, {title}"),
    })
}

pub fn app() -> Router {
    Router::new()
        .route("/", get(root))
        .route("/hello/{title}", get(test))
}

pub mod environment;
