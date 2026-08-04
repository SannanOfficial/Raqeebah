use server::app;
use server::environment::Environment;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    let config = Environment::environment()?;
    println!("{}", config.database_url);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await?;
    println!("Server at {}", listener.local_addr()?);
    axum::serve(listener, app()).await?;

    Ok(())
}
