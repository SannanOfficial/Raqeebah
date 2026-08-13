use server::environment::{Environment, RepairMode};
use server::{ServerState, app, capabilities, db, partitions, sessions};
use server::{integrity, live, repair, signer_worker, signing, users};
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

    // Replace the superadmin and exit without binding a port
    if let Some(email) = &config.reset_superadmin {
        return reset_superadmin(&db_connection, email).await;
    }

    if let Some(mode) = config.repair_audit_actors {
        return repair_audit_actors(&db_connection, mode).await;
    }

    ensure_superadmin(&db_connection).await?;

    let capabilities =
        capabilities::detect_and_apply(&db_connection, config.enable_vector, config.embedding_dims)
            .await;

    partitions::ensure_partitions(&db_connection, 3, capabilities.trigram).await?;

    if let Err(e) = partitions::warn_on_default_partition(&db_connection).await {
        tracing::warn!(error = %e, "could not check the default partition");
    }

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

            if let Err(e) = partitions::warn_on_default_partition(&timer_pool).await {
                tracing::warn!(error = %e, "could not check the default partition");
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
        live: live::LiveHandle::new(),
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

async fn repair_audit_actors(
    db: &sqlx::PgPool,
    mode: RepairMode,
) -> Result<(), Box<dyn std::error::Error>> {
    let plan = repair::plan(db).await.map_err(|e| e.to_string())?;

    println!(
        "Scanned {} audit entries. {} reproduce their content hash, {} do not.",
        plan.scanned,
        plan.reproducing,
        plan.scanned - plan.reproducing
    );

    if plan.nothing_to_do() {
        println!("Nothing to repair.");
        return Ok(());
    }

    if !plan.suspect.is_empty() {
        println!("\nRefusing to write.\n");
        println!(
            "{} do not reproduce their content hash but still hold an actor id:\n",
            entries(plan.suspect.len())
        );
        for suspect in &plan.suspect {
            println!(
                "  seq {:>6}  {:<18}  {}",
                suspect.sequence_number, suspect.action, suspect.actor_id
            );
        }
        println!(
            "\nThe foreign key only ever nulled this column, so a mismatch on a populated\n\
             actor is a different change — something wrote to these rows directly. Repairing\n\
             around it would tidy away the evidence.\n\n\
             Nothing was written. Investigate these entries first."
        );
        return Err("refused: entries changed by something other than the foreign key".into());
    }

    if !plan.recovered.is_empty() {
        println!(
            "Candidate actor ids drawn from the log: {}\n",
            plan.candidates
        );
        println!("  seq     action              actor                     recovered actor id");
        for recovery in &plan.recovered {
            println!(
                "  {:>6}  {:<18}  {:<24}  {}",
                recovery.sequence_number,
                recovery.action,
                recovery.actor_email.as_deref().unwrap_or("(none)"),
                recovery.actor_id
            );
        }
        println!(
            "\nEach id reproduces its entry's stored content hash — a digest written before\n\
             the id was destroyed, and one this command never rewrites. A wrong id cannot\n\
             produce it."
        );
    }

    if !plan.unrecovered.is_empty() {
        println!(
            "\n{} not explained by any actor id present in the log:\n",
            entries(plan.unrecovered.len())
        );
        for entry in &plan.unrecovered {
            println!(
                "  seq {:>6}  {:<18}  {}",
                entry.sequence_number,
                entry.action,
                entry.actor_email.as_deref().unwrap_or("(none)")
            );
        }
        println!(
            "\nAn id is unrecoverable when the actor never appeared as the target of an\n\
             entry. These will remain content hash mismatches."
        );
    }

    if plan.foreign_key_present {
        println!(
            "\naudit_log.user_id still has a foreign key to users(id). The ids this recovers\n\
             belong to deleted users, so every write would be rejected. This database predates\n\
             the schema in crates/server/migrations/; apply the current schema first."
        );
        return Err("refused: the foreign key is still in place".into());
    }

    if !plan.can_update {
        println!(
            "\nThis database role cannot UPDATE audit_log — and that is correct. The table is\n\
             append-only for the application, and the repair must not weaken that. Re-run\n\
             with the owner role used to apply migrations:\n\n\
             \x20 --repair-audit-actors --apply --database-url \"$OWNER_DATABASE_URL\"\n\n\
             Nothing was changed."
        );
        return Err("refused: no UPDATE privilege on audit_log".into());
    }

    if mode == RepairMode::Report {
        println!(
            "\nNothing was written. Re-run with --apply to write {} ids.",
            plan.recovered.len()
        );
        return Ok(());
    }

    if plan.recovered.is_empty() {
        println!("\nNothing recoverable to write.");
        return Ok(());
    }

    let sequence_number = repair::apply(db, &plan).await.map_err(|e| e.to_string())?;

    println!(
        "\nRepaired {}. {} remain mismatched.",
        entries(plan.recovered.len()),
        plan.unrecovered.len()
    );
    println!("Recorded as audit entry {sequence_number} (repair_audit_actors).");
    println!("\nRun GET /verify/audit to confirm the chain, including its signatures.");

    tracing::info!(
        repaired = plan.recovered.len(),
        sequence_number,
        "audit actor ids repaired"
    );

    Ok(())
}

fn entries(n: usize) -> String {
    if n == 1 {
        "1 audit entry".to_string()
    } else {
        format!("{n} audit entries")
    }
}
