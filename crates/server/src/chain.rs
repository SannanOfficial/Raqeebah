use crate::error::{ApiError, ApiResult};
use chrono::{DateTime, DurationRound, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use std::collections::HashMap;
use uuid::Uuid;

const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

pub(crate) fn genesis_hash() -> &'static str {
    GENESIS_HASH
}

pub struct IncomingEvent {
    pub idempotency_key: String,
    pub run_id: String,
    pub status: String,
    pub message: Option<String>,
    pub metadata: Value,
    pub timestamp: DateTime<Utc>,
}

pub struct WriteOutcome {
    pub sequence_number: i64,
    pub chain_hash: String,
    /// False when the event was already recorded and this was a retry.
    pub inserted: bool,
}

pub(crate) fn hash_content(salt: &[u8], message: Option<&str>) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt);
    hasher.update(message.unwrap_or("").as_bytes());
    hex::encode(hasher.finalize())
}

pub(crate) fn compute_chain_hash(
    previous_chain_hash: &str,
    sequence_number: i64,
    service_id: Uuid,
    run_id: &str,
    status: &str,
    content_hash: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(previous_chain_hash.as_bytes());
    hasher.update(sequence_number.to_string().as_bytes());
    hasher.update(service_id.to_string().as_bytes());
    hasher.update(run_id.as_bytes());
    hasher.update(status.as_bytes());
    hasher.update(content_hash.as_bytes());
    hex::encode(hasher.finalize())
}

async fn current_head(
    tx: &mut Transaction<'_, Postgres>,
    service_id: Uuid,
) -> ApiResult<(i64, String)> {
    let row: Option<(i64, String)> = sqlx::query_as(
        "SELECT sequence_number, chain_hash FROM events \
          WHERE service_id = $1 \
          ORDER BY sequence_number DESC \
          LIMIT 1",
    )
    .bind(service_id)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(row.unwrap_or((0, GENESIS_HASH.to_string())))
}

async fn lock_service(tx: &mut Transaction<'_, Postgres>, service_id: Uuid) -> ApiResult<()> {
    let found: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM services WHERE id = $1 FOR UPDATE")
        .bind(service_id)
        .fetch_optional(&mut **tx)
        .await?;
    found.map(|_| ()).ok_or(ApiError::InvalidApiKey)
}

fn random_salt() -> [u8; 16] {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).expect("OS entropy source unavailable");
    salt
}

fn line_count(message: Option<&str>) -> i32 {
    message
        .map(|m| m.lines().count().max(1) as i32)
        .unwrap_or(1)
}

pub async fn write_events(
    tx: &mut Transaction<'_, Postgres>,
    service_id: Uuid,
    events: &[IncomingEvent],
) -> ApiResult<Vec<WriteOutcome>> {
    lock_service(tx, service_id).await?;
    let (mut sequence_number, mut previous_hash) = current_head(tx, service_id).await?;
    let mut outcomes = Vec::with_capacity(events.len());

    for event in events {
        if event.status != "log" {
            let existing: Option<(i64,)> = sqlx::query_as(
                "SELECT sequence_number FROM events \
                  WHERE service_id = $1 AND run_id = $2 AND status = $3 \
                  LIMIT 1",
            )
            .bind(service_id)
            .bind(&event.run_id)
            .bind(&event.status)
            .fetch_optional(&mut **tx)
            .await?;

            if existing.is_some() {
                outcomes.push(WriteOutcome {
                    sequence_number,
                    chain_hash: previous_hash.clone(),
                    inserted: false,
                });
                continue;
            }
        }

        let salt = random_salt();
        let content_hash = hash_content(&salt, event.message.as_deref());
        let next_sequence = sequence_number + 1;
        let chain_hash = compute_chain_hash(
            &previous_hash,
            next_sequence,
            service_id,
            &event.run_id,
            &event.status,
            &content_hash,
        );

        let inserted: Option<(i64,)> = sqlx::query_as(
            "INSERT INTO events ( \
                idempotency_key, service_id, run_id, sequence_number, status, \
                message, content_salt, content_hash, chain_hash, line_count, \
                metadata, timestamp \
             ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
             ON CONFLICT DO NOTHING \
             RETURNING sequence_number",
        )
        .bind(&event.idempotency_key)
        .bind(service_id)
        .bind(&event.run_id)
        .bind(next_sequence)
        .bind(&event.status)
        .bind(event.message.as_deref())
        .bind(&salt[..])
        .bind(&content_hash)
        .bind(&chain_hash)
        .bind(line_count(event.message.as_deref()))
        .bind(&event.metadata)
        .bind(event.timestamp)
        .fetch_optional(&mut **tx)
        .await?;

        match inserted {
            Some(_) => {
                sequence_number = next_sequence;
                previous_hash = chain_hash.clone();
                outcomes.push(WriteOutcome {
                    sequence_number: next_sequence,
                    chain_hash,
                    inserted: true,
                });
            }
            None => {
                outcomes.push(WriteOutcome {
                    sequence_number,
                    chain_hash: previous_hash.clone(),
                    inserted: false,
                });
            }
        }
    }

    update_rollups(tx, service_id, events, &outcomes).await?;

    Ok(outcomes)
}

async fn update_rollups(
    tx: &mut Transaction<'_, Postgres>,
    service_id: Uuid,
    events: &[IncomingEvent],
    outcomes: &[WriteOutcome],
) -> ApiResult<()> {
    // Two buckets per event: one keyed on the sender's claimed time, one on
    // arrival. Neither timestamp is authoritative, so charts offer the same
    // choice the event timeline does, to choose one or the other when viewing.
    let received_at = Utc::now();
    let mut counts: HashMap<(DateTime<Utc>, &str, &str), i64> = HashMap::new();

    for (event, outcome) in events.iter().zip(outcomes) {
        if !outcome.inserted {
            continue;
        }

        let sender_bucket = truncate_to_hour(event.timestamp);
        let received_bucket = truncate_to_hour(received_at);

        *counts
            .entry((sender_bucket, event.status.as_str(), "sender"))
            .or_insert(0) += 1;
        *counts
            .entry((received_bucket, event.status.as_str(), "received"))
            .or_insert(0) += 1;
    }

    for ((bucket, status, source), count) in counts {
        sqlx::query(
            "INSERT INTO event_rollups \
                (service_id, bucket_hour, status, bucket_source, event_count) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (service_id, bucket_hour, status, bucket_source) \
             DO UPDATE SET event_count = event_rollups.event_count + EXCLUDED.event_count",
        )
        .bind(service_id)
        .bind(bucket)
        .bind(status)
        .bind(source)
        .bind(count)
        .execute(&mut **tx)
        .await?;
    }

    Ok(())
}

fn truncate_to_hour(t: DateTime<Utc>) -> DateTime<Utc> {
    t.duration_trunc(chrono::TimeDelta::hours(1)).unwrap_or(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chain_hash_changes_with_any_input() {
        let id = Uuid::nil();
        let base = compute_chain_hash("prev", 1, id, "run", "log", "content");
        assert_ne!(
            base,
            compute_chain_hash("other", 1, id, "run", "log", "content")
        );
        assert_ne!(
            base,
            compute_chain_hash("prev", 2, id, "run", "log", "content")
        );
        assert_ne!(
            base,
            compute_chain_hash("prev", 1, id, "run2", "log", "content")
        );
        assert_ne!(
            base,
            compute_chain_hash("prev", 1, id, "run", "init", "content")
        );
        assert_ne!(
            base,
            compute_chain_hash("prev", 1, id, "run", "log", "other")
        );
    }

    #[test]
    fn same_message_hashes_differently_under_different_salts() {
        let a = hash_content(b"salt-one", Some("hello"));
        let b = hash_content(b"salt-two", Some("hello"));
        assert_ne!(a, b);
    }

    #[test]
    fn content_hash_is_deterministic() {
        let salt = b"fixed";
        assert_eq!(hash_content(salt, Some("x")), hash_content(salt, Some("x")));
    }

    #[test]
    fn line_count_handles_multiline_and_empty() {
        assert_eq!(line_count(Some("one")), 1);
        assert_eq!(line_count(Some("one\ntwo\nthree")), 3);
        assert_eq!(line_count(None), 1);
        assert_eq!(line_count(Some("")), 1);
    }
}
