use sqlx::{PgPool, SqlitePool, sqlite::SqliteConnectOptions};
use std::str::FromStr;

/// A hash chain proves that records were not altered, but nothing inside a
/// chain attests to its own length; deleting the most recent N events leaves
/// a shorter chain that still nonetheless verifies. These checkpoints are what
/// make truncation detectable: if Postgres reports a chain head behind what
/// was recorded here, events have been removed.
///
/// This file is security-critical and should be backed up separately from the
/// database. Storing both in the same environment defeats the separation. It essentially acts
/// as an anchor, albeit an internal one.
#[derive(Clone)]
pub struct IntegrityStore {
    pool: SqlitePool,
}

#[derive(Debug, Clone)]
pub struct Checkpoint {
    pub service_id: String,
    pub sequence_number: i64,
    pub chain_head: String,
}

impl IntegrityStore {
    /// Closes the store, checkpointing the write-ahead log.
    ///
    /// This matters more here than for an ordinary database. WAL mode with
    /// `synchronous = NORMAL` leaves recent commits in the `-wal` sidecar, and
    /// this file is meant to be backed up separately from Postgres — so a `.db`
    /// copied after an abrupt kill is missing exactly the most recent
    /// checkpoints, which are the ones that would evidence a truncation.
    ///
    /// Must be called after the signing worker has finished: it is the last
    /// writer, and closing first would make its final `record` fail against a
    /// closed pool, leaving a signature in Postgres with no checkpoint beside
    /// it — which the next boot's `reconcile` then reports as `Ahead`.
    pub async fn close(&self) {
        self.pool.close().await;
    }

    pub async fn open(path: &str) -> Result<Self, sqlx::Error> {
        let options = SqliteConnectOptions::from_str(path)?
            .create_if_missing(true)
            // WAL improves concurrent read/write behaviour; NORMAL sync is
            // durable enough given a lost checkpoint is recoverable.
            .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal)
            .synchronous(sqlx::sqlite::SqliteSynchronous::Normal);

        let pool = SqlitePool::connect_with(options).await?;

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS checkpoints ( \
                service_id       TEXT PRIMARY KEY, \
                sequence_number  INTEGER NOT NULL, \
                chain_head       TEXT NOT NULL, \
                signed_at        TEXT NOT NULL \
             )",
        )
        .execute(&pool)
        .await?;

        // Things that must happen exactly once, recorded here rather than in
        // Postgres for the same reason the checkpoints are: whoever can rewrite
        // the database must not also be able to say it never happened.
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS markers ( \
                name         TEXT PRIMARY KEY, \
                value        TEXT NOT NULL, \
                recorded_at  TEXT NOT NULL \
             )",
        )
        .execute(&pool)
        .await?;

        tracing::info!(path, "integrity store opened");
        Ok(Self { pool })
    }

    pub async fn marker(&self, name: &str) -> Result<Option<String>, sqlx::Error> {
        let row: Option<(String,)> = sqlx::query_as("SELECT value FROM markers WHERE name = ?1")
            .bind(name)
            .fetch_optional(&self.pool)
            .await?;

        Ok(row.map(|(value,)| value))
    }

    /// Records a marker. The first value written stands; a second call with the
    /// same name changes nothing.
    pub async fn set_marker(&self, name: &str, value: &str) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO markers (name, value, recorded_at) \
             VALUES (?1, ?2, datetime('now')) \
             ON CONFLICT(name) DO NOTHING",
        )
        .bind(name)
        .bind(value)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn record(
        &self,
        service_id: &str,
        sequence_number: i64,
        chain_head: &str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(
            "INSERT INTO checkpoints (service_id, sequence_number, chain_head, signed_at) \
             VALUES (?1, ?2, ?3, datetime('now')) \
             ON CONFLICT(service_id) DO UPDATE SET \
                sequence_number = excluded.sequence_number, \
                chain_head      = excluded.chain_head, \
                signed_at       = excluded.signed_at",
        )
        .bind(service_id)
        .bind(sequence_number)
        .bind(chain_head)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn get(&self, service_id: &str) -> Result<Option<Checkpoint>, sqlx::Error> {
        let row: Option<(i64, String)> = sqlx::query_as(
            "SELECT sequence_number, chain_head FROM checkpoints WHERE service_id = ?1",
        )
        .bind(service_id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|(sequence_number, chain_head)| Checkpoint {
            service_id: service_id.to_string(),
            sequence_number,
            chain_head,
        }))
    }

    pub async fn all(&self) -> Result<Vec<Checkpoint>, sqlx::Error> {
        let rows: Vec<(String, i64, String)> =
            sqlx::query_as("SELECT service_id, sequence_number, chain_head FROM checkpoints")
                .fetch_all(&self.pool)
                .await?;

        Ok(rows
            .into_iter()
            .map(|(service_id, sequence_number, chain_head)| Checkpoint {
                service_id,
                sequence_number,
                chain_head,
            })
            .collect())
    }
}

#[derive(Debug, PartialEq)]
pub enum Reconciliation {
    /// Postgres and the checkpoint agree.
    Match,
    /// Postgres is ahead — events were written after the last checkpoint.
    /// Understandable after a crash between commit and checkpoint write.
    Ahead { by: i64 },
    /// Postgres is behind the checkpoint. Events have been removed.
    Truncated { missing: i64 },
    /// Sequence numbers agree but the hash does not. The chain itself was rewritten.
    HeadMismatch,
}

pub async fn reconcile(store: &IntegrityStore, pg: &PgPool) -> Result<(), sqlx::Error> {
    let checkpoints = store.all().await?;

    if checkpoints.is_empty() {
        tracing::info!("no checkpoints recorded yet; nothing to reconcile");
        return Ok(());
    }

    let mut truncations = 0;
    let mut mismatches = 0;

    for checkpoint in &checkpoints {
        let service_uuid = match uuid::Uuid::parse_str(&checkpoint.service_id) {
            Ok(u) => u,
            Err(e) => {
                tracing::warn!(
                    service_id = %checkpoint.service_id,
                    error = %e,
                    "checkpoint holds an unparseable service id; skipping"
                );
                continue;
            }
        };

        let head: Option<(i64, String)> = sqlx::query_as(
            "SELECT sequence_number, chain_hash FROM events \
              WHERE service_id = $1 \
              ORDER BY sequence_number DESC \
              LIMIT 1",
        )
        .bind(service_uuid)
        .fetch_optional(pg)
        .await?;

        let outcome = match head {
            None => Reconciliation::Truncated {
                missing: checkpoint.sequence_number,
            },
            Some((seq, hash)) => {
                if seq > checkpoint.sequence_number {
                    Reconciliation::Ahead {
                        by: seq - checkpoint.sequence_number,
                    }
                } else if seq < checkpoint.sequence_number {
                    Reconciliation::Truncated {
                        missing: checkpoint.sequence_number - seq,
                    }
                } else if hash != checkpoint.chain_head {
                    Reconciliation::HeadMismatch
                } else {
                    Reconciliation::Match
                }
            }
        };

        match outcome {
            Reconciliation::Match => {}
            Reconciliation::Ahead { by } => {
                tracing::info!(
                    service_id = %checkpoint.service_id,
                    events = by,
                    "checkpoint behind live chain; recovering forward"
                );
            }
            Reconciliation::Truncated { missing } => {
                truncations += 1;
                tracing::error!(
                    service_id = %checkpoint.service_id,
                    missing,
                    "INTEGRITY ALERT: events are missing from this service's chain"
                );
            }
            Reconciliation::HeadMismatch => {
                mismatches += 1;
                tracing::error!(
                    service_id = %checkpoint.service_id,
                    sequence_number = checkpoint.sequence_number,
                    "INTEGRITY ALERT: chain head does not match the recorded checkpoint"
                );
            }
        }
    }

    if truncations == 0 && mismatches == 0 {
        tracing::info!(
            services = checkpoints.len(),
            "all chain checkpoints reconciled"
        );
    } else {
        tracing::error!(
            truncations,
            mismatches,
            "integrity reconciliation found discrepancies; run a full chain verification"
        );
    }

    Ok(())
}
