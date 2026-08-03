use server::app;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await?;
    println!("Server at {}", listener.local_addr()?);
    axum::serve(listener, app()).await?;
    Ok(())
}
