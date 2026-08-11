use server::environment::Environment;
use server::{ServerState, app, db, partitions};
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    let config = Environment::load()?;

    let db_connection = db::connect(&config.database_url).await?;
    sqlx::query("SELECT 1").execute(&db_connection).await?;
    println!("Database connected");

    partitions::ensure_partitions(&db_connection, 3).await?;

    let timer_pool = db_connection.clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(86_400));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            if let Err(e) = partitions::ensure_partitions(&timer_pool, 3).await {
                tracing::error!(error = %e, "partition creation failed");
            }
        }
    });

    let state = ServerState {
        db: db_connection,
        config: Arc::new(config),
    };

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await?;
    println!("Server at {}", listener.local_addr()?);
    axum::serve(listener, app(state)).await?;

    Ok(())
}
