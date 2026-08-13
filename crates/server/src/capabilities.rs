use sqlx::{AssertSqlSafe, PgPool};

#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct Capabilities {
    pub trigram: bool,
    pub vector: bool,
    pub events_append_only: bool,
    pub audit_append_only: bool,
}

impl Capabilities {
    pub fn fully_hardened(&self) -> bool {
        self.events_append_only && self.audit_append_only
    }
}

pub async fn detect_and_apply(
    pool: &PgPool,
    want_vector: bool,
    embedding_dims: i32,
) -> Capabilities {
    let mut capabilities = Capabilities::default();

    capabilities.trigram = match apply_trigram(pool).await {
        Ok(applied) => applied,
        Err(e) => {
            tracing::warn!(error = %e, "trigram setup failed; substring search disabled");
            false
        }
    };

    if want_vector {
        capabilities.vector = match apply_vector(pool, embedding_dims).await {
            Ok(applied) => applied,
            Err(e) => {
                tracing::warn!(error = %e, "pgvector setup failed; semantic search disabled");
                false
            }
        };
    } else {
        tracing::info!("semantic search not enabled in config; skipping pgvector");
    }

    check_hardening(pool, &mut capabilities).await;

    capabilities
}

/// Refuses to start when the stored vectors are a different width from the ones
/// this model produces.
///
/// `apply_vector` creates the table with `CREATE TABLE IF NOT EXISTS`, so once
/// it exists the width is fixed. Swapping the model afterwards would leave the
/// column untouched and every insert would fail with a pgvector dimension
/// error and no obvious cause — a failure that surfaces one log line at a time,
/// forever, far from the change that caused it. Better to refuse at boot and
/// say exactly what to do.
///
/// pgvector stores the declared width directly in `atttypmod`, unlike varchar's
/// length-plus-header.
pub async fn check_embedding_dimensions(
    pool: &PgPool,
    model_dimensions: usize,
) -> Result<(), String> {
    let stored: Option<(i32,)> = sqlx::query_as(
        "SELECT a.atttypmod FROM pg_attribute a \
          WHERE a.attrelid = to_regclass('event_embeddings') \
            AND a.attname = 'embedding' AND a.attnum > 0 AND NOT a.attisdropped",
    )
    .fetch_optional(pool)
    .await
    .map_err(|e| format!("could not read the embedding column width: {e}"))?;

    // No table yet, so nothing can disagree — the first `apply_vector` will
    // create it at the model's width.
    let Some((stored,)) = stored else {
        return Ok(());
    };

    if stored <= 0 {
        return Ok(());
    }

    if stored as usize != model_dimensions {
        return Err(format!(
            "event_embeddings.embedding is vector({stored}) but the configured model \
             produces {model_dimensions} dimensions. Every insert would be rejected. \
             Point EMBEDDING_MODEL_PATH at a {stored}-dimension model, or drop the \
             event_embeddings table to rebuild it at {model_dimensions} — dropping it \
             discards existing embeddings, not events."
        ));
    }

    Ok(())
}

async fn is_available(pool: &PgPool, name: &str) -> Result<bool, sqlx::Error> {
    let found: Option<(String,)> =
        sqlx::query_as("SELECT name FROM pg_available_extensions WHERE name = $1")
            .bind(name)
            .fetch_optional(pool)
            .await?;
    Ok(found.is_some())
}

async fn apply_trigram(pool: &PgPool) -> Result<bool, sqlx::Error> {
    if !is_available(pool, "pg_trgm").await? {
        tracing::warn!("pg_trgm not installed on this server; substring search disabled");
        return Ok(false);
    }

    sqlx::query("CREATE EXTENSION IF NOT EXISTS pg_trgm")
        .execute(pool)
        .await?;

    // Postgres rejects CREATE INDEX CONCURRENTLY on a partitioned parent, so
    // the index is built on each partition individually.
    let partitions = list_partitions(pool).await?;
    for partition in &partitions {
        create_trigram_index(pool, partition).await?;
    }

    tracing::info!(
        partitions = partitions.len(),
        "pg_trgm ready; substring search enabled"
    );
    Ok(true)
}

pub async fn list_partitions(pool: &PgPool) -> Result<Vec<String>, sqlx::Error> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT child.relname \
           FROM pg_inherits \
           JOIN pg_class parent ON pg_inherits.inhparent = parent.oid \
           JOIN pg_class child  ON pg_inherits.inhrelid  = child.oid \
          WHERE parent.relname = 'events'",
    )
    .fetch_all(pool)
    .await?;

    Ok(rows.into_iter().map(|(name,)| name).collect())
}

pub async fn create_trigram_index(pool: &PgPool, partition: &str) -> Result<(), sqlx::Error> {
    // Safe: partition names come from pg_inherits or are generated from the
    // system clock, not from user input.
    let sql = format!(
        "CREATE INDEX CONCURRENTLY IF NOT EXISTS {partition}_message_trgm_idx \
         ON {partition} USING GIN (message gin_trgm_ops)"
    );
    sqlx::query(AssertSqlSafe(sql)).execute(pool).await?;
    Ok(())
}

async fn apply_vector(pool: &PgPool, dims: i32) -> Result<bool, sqlx::Error> {
    if !is_available(pool, "vector").await? {
        tracing::warn!("pgvector not installed on this server; semantic search disabled");
        return Ok(false);
    }

    sqlx::query("CREATE EXTENSION IF NOT EXISTS vector")
        .execute(pool)
        .await?;

    // Fairly safe since value comes from config, not user input
    let create_table = format!(
        "CREATE TABLE IF NOT EXISTS event_embeddings ( \
            event_id   UUID NOT NULL, \
            event_ts   TIMESTAMPTZ NOT NULL, \
            embedding  vector({dims}) NOT NULL, \
            created_at TIMESTAMPTZ NOT NULL DEFAULT now(), \
            PRIMARY KEY (event_id, event_ts), \
            FOREIGN KEY (event_id, event_ts) \
                REFERENCES events(id, timestamp) ON DELETE CASCADE \
         )"
    );
    sqlx::query(AssertSqlSafe(create_table))
        .execute(pool)
        .await?;

    sqlx::query(
        "CREATE INDEX CONCURRENTLY IF NOT EXISTS event_embeddings_hnsw_idx \
         ON event_embeddings USING hnsw (embedding vector_cosine_ops)",
    )
    .execute(pool)
    .await?;

    tracing::info!(dims, "pgvector ready; semantic search enabled");
    Ok(true)
}

/// Append only is much preferred for immutability at a database level, although, is not
/// strictly required as the software verifies database records at an application level as
/// well, but append-only permissions would prevent it too instead of simply detecting it.
async fn is_append_only(pool: &PgPool, table: &str) -> Result<bool, sqlx::Error> {
    let row: (bool, bool) = sqlx::query_as(
        "SELECT \
            has_table_privilege(current_user, $1, 'UPDATE'), \
            has_table_privilege(current_user, $1, 'DELETE')",
    )
    .bind(table)
    .fetch_one(pool)
    .await?;

    Ok(!row.0 && !row.1)
}

async fn check_hardening(pool: &PgPool, capabilities: &mut Capabilities) {
    match is_append_only(pool, "events").await {
        Ok(v) => capabilities.events_append_only = v,
        Err(e) => tracing::warn!(error = %e, "could not determine privileges on events"),
    }

    match is_append_only(pool, "audit_log").await {
        Ok(v) => capabilities.audit_append_only = v,
        Err(e) => tracing::warn!(error = %e, "could not determine privileges on audit_log"),
    }

    if capabilities.fully_hardened() {
        tracing::info!("database-level append-only enforcement active on events and audit_log");
    } else {
        tracing::warn!(
            events_append_only = capabilities.events_append_only,
            audit_append_only = capabilities.audit_append_only,
            "running without database-level append-only enforcement; \
             immutability relies on application logic only — see docs for hardening"
        );
    }
}
