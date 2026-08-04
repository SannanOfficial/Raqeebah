use server::app;
use server::environment::Environment;
use std::env;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    let env_vars = Environment::environment()?;
    let args: Vec<String> = env::args().collect();
    println!("{}", env_vars.database_url);

    if args.len() > 1 {
        println!("{}", args[2]);
    }

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await?;
    println!("Server at {}", listener.local_addr()?);
    axum::serve(listener, app()).await?;

    Ok(())
}
