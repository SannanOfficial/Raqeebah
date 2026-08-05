use std::sync::Arc;

use server::environment::Environment;
use server::{ServerState, app, db};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    let config = Environment::load()?;

    let db_connection = db::connect(&config.database_url).await?;

    sqlx::query("SELECT 1").execute(&db_connection).await?;
    println!("Database connected");

    let state = ServerState {
        db: db_connection,
        config: Arc::new(config),
    };

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await?;
    println!("Server at {}", listener.local_addr()?);
    axum::serve(listener, app(state)).await?;

    Ok(())
}
