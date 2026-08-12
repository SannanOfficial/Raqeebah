use server::environment::Environment;
use server::{ServerState, app, capabilities, db, partitions, sessions};
use server::{integrity, signer_worker, signing, users};
use std::io::{IsTerminal, Write};
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt::init();
    dotenvy::dotenv().ok();

    let config = Environment::load()?;

    let db_connection = db::connect(&config.database_url).await?;
    sqlx::query("SELECT 1").execute(&db_connection).await?;
    tracing::info!("database connected");

    // One-shot recovery mode: replace the superadmin and exit without binding
    // a port. Reachable only from the host, which is the point; it is the
    // escape hatch when nobody can log in.
    if let Some(email) = &config.reset_superadmin {
        return reset_superadmin(&db_connection, email).await;
    }

    ensure_superadmin(&db_connection).await?;

    let capabilities =
        capabilities::detect_and_apply(&db_connection, config.enable_vector, config.embedding_dims)
            .await;

    partitions::ensure_partitions(&db_connection, 3, capabilities.trigram).await?;

    let signer = signing::load_or_create(std::path::Path::new(&config.signing_key_path))?;
    tracing::info!(key_id = %signer.key_id(), "signing key ready");

    let integrity = integrity::IntegrityStore::open(&config.integrity_store_path).await?;
    integrity::reconcile(&integrity, &db_connection).await?;

    let timer_pool = db_connection.clone();
    let timer_trigram = capabilities.trigram;
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(86_400));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            if let Err(e) = partitions::ensure_partitions(&timer_pool, 3, timer_trigram).await {
                tracing::error!(error = %e, "partition creation failed");
            }
        }
    });

    let session_pool = db_connection.clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(3_600));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            match sessions::purge_expired(&session_pool).await {
                Ok(n) if n > 0 => tracing::debug!(purged = n, "expired sessions removed"),
                Ok(_) => {}
                Err(e) => tracing::error!(error = %e, "session cleanup failed"),
            }
        }
    });

    if config.admin_token.is_none() {
        tracing::warn!(
            "ADMIN_TOKEN is not set; service registration is open to anyone who \
             can reach this server — set it before exposing the server publicly"
        );
    }

    let signer = Arc::new(signer);
    let signer_worker =
        signer_worker::spawn(db_connection.clone(), integrity.clone(), signer.clone());

    let state = ServerState {
        db: db_connection,
        config: Arc::new(config),
        capabilities,
        signer,
        integrity,
        signer_worker,
    };

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000").await?;
    tracing::info!(address = %listener.local_addr()?, "server listening");
    axum::serve(listener, app(state)).await?;

    Ok(())
}

async fn ensure_superadmin(db: &sqlx::PgPool) -> Result<(), Box<dyn std::error::Error>> {
    if let Some((_, email)) = users::find_superadmin(db).await? {
        tracing::debug!(email, "superadmin present");
        return Ok(());
    }

    tracing::warn!("no superadmin account exists");

    let (email, password) = if std::io::stdin().is_terminal() {
        println!("\nNo superadmin exists yet. Create one now.");
        print!("Email: ");
        std::io::stdout().flush()?;

        let mut email = String::new();
        std::io::stdin().read_line(&mut email)?;

        let password = rpassword::prompt_password("Password: ")?;
        let confirm = rpassword::prompt_password("Confirm password: ")?;

        if password != confirm {
            return Err("passwords did not match".into());
        }

        (email.trim().to_string(), password)
    } else {
        let email = std::env::var("INITIAL_SUPERADMIN_EMAIL").map_err(|_| {
            "no superadmin exists and no terminal is attached. Set \
             INITIAL_SUPERADMIN_EMAIL and INITIAL_SUPERADMIN_PASSWORD, or run \
             the server interactively once."
        })?;

        let password = std::env::var("INITIAL_SUPERADMIN_PASSWORD")
            .map_err(|_| "INITIAL_SUPERADMIN_PASSWORD is not set")?;

        (email, password)
    };

    let id = users::create_user(db, &email, &password, users::Role::Superadmin)
        .await
        .map_err(|e| e.to_string())?;

    tracing::info!(%id, email, "superadmin created");
    Ok(())
}

/// DEMOTES previous superadmin instead of outright deleting.
async fn reset_superadmin(
    db: &sqlx::PgPool,
    email: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some((_, current)) = users::find_superadmin(db).await? {
        println!("Current superadmin: {current}");
        println!("This will demote them to admin and make '{email}' superadmin.");
        print!("Type 'yes' to continue: ");
        std::io::stdout().flush()?;

        let mut confirm = String::new();
        std::io::stdin().read_line(&mut confirm)?;

        if confirm.trim() != "yes" {
            return Err("cancelled".into());
        }
    }

    let password = rpassword::prompt_password("Password for the superadmin: ")?;
    let confirm = rpassword::prompt_password("Confirm password: ")?;

    if password != confirm {
        return Err("passwords did not match".into());
    }

    let (id, demoted) = users::reset_superadmin(db, email, &password)
        .await
        .map_err(|e| e.to_string())?;

    match demoted {
        Some(previous) => {
            tracing::info!(%id, email, previous, "superadmin reset; previous holder demoted to admin")
        }
        None => tracing::info!(%id, email, "superadmin created"),
    }

    Ok(())
}
