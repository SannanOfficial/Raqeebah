use sqlx::{AssertSqlSafe, PgPool};

#[derive(Clone, Copy, Debug, Default)]
pub struct Capabilities {
    pub trigram: bool,
    pub vector: bool,
}

async fn is_available(pool: &PgPool, name: &str) -> Result<bool, sqlx::Error> {
    let found: Option<(String,)> =
        sqlx::query_as("SELECT name FROM pg_available_extensions WHERE name = $1")
            .bind(name)
            .fetch_optional(pool)
            .await?;

    Ok(found.is_some())
}

/// Optional extensions' detection and state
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

    capabilities
}

async fn apply_trigram(pool: &PgPool) -> Result<bool, sqlx::Error> {
    if !is_available(pool, "pg_trgm").await? {
        tracing::warn!("pg_trgm not installed on this server; substring search disabled");
        return Ok(false);
    }

    sqlx::query("CREATE EXTENSION IF NOT EXISTS pg_trgm")
        .execute(pool)
        .await?;

    sqlx::query(
        "CREATE INDEX CONCURRENTLY IF NOT EXISTS events_message_trgm_idx \
         ON events USING GIN (message gin_trgm_ops)",
    )
    .execute(pool)
    .await?;

    tracing::info!("pg_trgm ready; substring search enabled");
    Ok(true)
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
