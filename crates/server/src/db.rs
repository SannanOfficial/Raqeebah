use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

/// Opens the pool.
///
/// The size is configurable because this process is not only an ingest
/// endpoint: it also holds an SSE stream open per dashboard tab and answers the
/// dashboard's queries, and those hold connections for very different lengths
/// of time. `ratelimit::MAX_IN_FLIGHT_PER_SERVICE` and
/// `login_max_concurrent` are both sized against this number, so raising it
/// without raising them is safe, and lowering it is not.
pub async fn connect(database_url: &str, max_connections: u32) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(max_connections.max(1))
        .connect(database_url)
        .await
}
