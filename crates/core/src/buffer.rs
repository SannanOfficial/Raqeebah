use crate::error::{CoreError, Result};
use crate::event::{Event, LOG};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use uuid::Uuid;

/// How long a claim is honoured before another process may take the rows back.
///
/// Comfortably above the sender's 30-second per-attempt timeout, so a slow
/// request is never mistaken for a dead process.
const LEASE_SECONDS: i64 = 120;

/// The server rejects timestamps more than 90 days old with `bad_request`, and
/// `bad_request` is not retryable — such a row would sit at the head of the
/// queue forever. Seven days keeps a wide margin and bounds how stale a
/// delivered event can be.
const MAX_AGE_SECONDS: i64 = 7 * 24 * 3600;

const MAX_ROWS: i64 = 100_000;
const MAX_BYTES: i64 = 256 * 1024 * 1024;

const DROPPED_EVENTS: &str = "dropped_events";

pub struct Claimed {
    pub ids: Vec<i64>,
    pub payloads: Vec<String>,
}

impl Claimed {
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
}

pub struct Buffer {
    conn: Connection,
    /// Random per process, not the pid. Pids are reused, and a reused pid would
    /// let a fresh process delete rows a dead one had claimed — silently
    /// dropping events that were never sent.
    token: String,
}

impl Buffer {
    /// Opens the buffer for one service.
    ///
    /// One database per service: batches are per-service anyway (the
    /// `x-service-id` header identifies exactly one), so a shared file would
    /// need service partitioning in every query and would serialise unrelated
    /// senders against each other.
    pub fn open(dir: &Path, service_id: Uuid) -> Result<Self> {
        std::fs::create_dir_all(dir).map_err(|e| {
            CoreError::Buffer(format!(
                "could not create the buffer directory {}: {e}",
                dir.display()
            ))
        })?;

        let path = dir.join(format!("{service_id}.db"));
        let conn = Connection::open(&path)
            .map_err(|e| CoreError::Buffer(format!("could not open {}: {e}", path.display())))?;

        conn.pragma_update(None, "journal_mode", "WAL")
            .and_then(|_| conn.pragma_update(None, "synchronous", "NORMAL"))
            .and_then(|_| conn.pragma_update(None, "busy_timeout", 5000))
            .map_err(|e| {
                CoreError::Buffer(format!("could not configure {}: {e}", path.display()))
            })?;

        conn.execute_batch(SCHEMA)
            .map_err(|e| CoreError::Buffer(format!("could not prepare {}: {e}", path.display())))?;

        Ok(Buffer {
            conn,
            token: claim_token(),
        })
    }

    /// A buffer with no file behind it.
    ///
    /// Public, and not test-only, because an application embedding the SDK may
    /// not want a SQLite file appearing beside it. The cost is the whole point
    /// of the durable buffer: unsent events die with the process. That has to
    /// be a choice someone makes, never a default they stumble into.
    pub fn in_memory() -> Self {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        Buffer {
            conn,
            token: claim_token(),
        }
    }

    /// Persists an event before any attempt to send it.
    ///
    /// Serialized exactly once, here. Every later attempt resends these bytes
    /// unchanged — see `event::batch_body`.
    pub fn enqueue(&self, event: &Event) -> Result<()> {
        let payload = serde_json::to_string(event)
            .map_err(|e| CoreError::Buffer(format!("could not serialize an event: {e}")))?;

        self.conn
            .execute(
                "INSERT INTO outbox (run_id, status, payload, byte_len, created_at) \
                 VALUES (?1, ?2, ?3, ?4, unixepoch())",
                params![event.run_id, event.status, payload, payload.len() as i64],
            )
            .map_err(|e| CoreError::Buffer(format!("could not buffer an event: {e}")))?;

        Ok(())
    }

    /// Persists several events in one transaction.
    ///
    /// The SDK's producers are async tasks that hand events to a thread, and a
    /// caller is told its event is safe only once the row is committed. One
    /// transaction per event would make that promise cost an fsync each; one
    /// transaction per drained batch amortises it, and the whole batch either
    /// lands or does not — which is what lets the failure be reported to every
    /// waiting caller at once rather than to some of them.
    ///
    /// `mut` because a transaction borrows the connection exclusively.
    pub fn enqueue_all(&mut self, events: &[Event]) -> Result<()> {
        if events.is_empty() {
            return Ok(());
        }

        let tx = self
            .conn
            .transaction()
            .map_err(|e| CoreError::Buffer(format!("could not buffer events: {e}")))?;

        {
            let mut stmt = tx
                .prepare(
                    "INSERT INTO outbox (run_id, status, payload, byte_len, created_at) \
                     VALUES (?1, ?2, ?3, ?4, unixepoch())",
                )
                .map_err(|e| CoreError::Buffer(format!("could not buffer events: {e}")))?;

            for event in events {
                let payload = serde_json::to_string(event)
                    .map_err(|e| CoreError::Buffer(format!("could not serialize an event: {e}")))?;

                stmt.execute(params![
                    event.run_id,
                    event.status,
                    payload,
                    payload.len() as i64
                ])
                .map_err(|e| CoreError::Buffer(format!("could not buffer an event: {e}")))?;
            }
        }

        tx.commit()
            .map_err(|e| CoreError::Buffer(format!("could not buffer events: {e}")))?;

        Ok(())
    }

    /// Takes up to `limit` available rows, oldest first.
    ///
    /// Oldest-first is what makes leftovers from a previous invocation drain
    /// ahead of this run's own events without a separate code path.
    ///
    /// The subquery form is required: `UPDATE … ORDER BY … LIMIT` needs
    /// `SQLITE_ENABLE_UPDATE_DELETE_LIMIT`, which the bundled amalgamation does
    /// not compile in.
    pub fn claim(&mut self, limit: usize) -> Result<Claimed> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| CoreError::Buffer(format!("could not claim events: {e}")))?;

        let rows: Vec<(i64, String)> = {
            let mut stmt = tx
                .prepare(
                    "UPDATE outbox SET claimed_by = ?1, claimed_at = unixepoch() \
                      WHERE id IN (SELECT id FROM outbox WHERE claimed_by IS NULL \
                                    ORDER BY id LIMIT ?2) \
                  RETURNING id, payload",
                )
                .map_err(|e| CoreError::Buffer(format!("could not claim events: {e}")))?;

            let mapped = stmt
                .query_map(params![self.token, limit as i64], |row| {
                    Ok((row.get(0)?, row.get(1)?))
                })
                .map_err(|e| CoreError::Buffer(format!("could not claim events: {e}")))?;

            mapped
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|e| CoreError::Buffer(format!("could not claim events: {e}")))?
        };

        tx.commit()
            .map_err(|e| CoreError::Buffer(format!("could not claim events: {e}")))?;

        let (ids, payloads) = rows.into_iter().unzip();
        Ok(Claimed { ids, payloads })
    }

    /// Deletes delivered rows. Only ever called on a 2xx.
    ///
    /// Note that `inserted: false` in a batch result is success — it means the
    /// server already had that event. Treating it as a failure would resend
    /// forever.
    pub fn ack(&self, ids: &[i64]) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let mut stmt = self
            .conn
            .prepare("DELETE FROM outbox WHERE id = ?1")
            .map_err(|e| CoreError::Buffer(format!("could not clear delivered events: {e}")))?;
        for id in ids {
            stmt.execute(params![id])
                .map_err(|e| CoreError::Buffer(format!("could not clear delivered events: {e}")))?;
        }
        Ok(())
    }

    /// Returns rows to the queue after a failed attempt.
    pub fn nack(&self, ids: &[i64]) -> Result<()> {
        if ids.is_empty() {
            return Ok(());
        }
        let mut stmt = self
            .conn
            .prepare(
                "UPDATE outbox SET claimed_by = NULL, claimed_at = NULL, attempts = attempts + 1 \
                  WHERE id = ?1",
            )
            .map_err(|e| CoreError::Buffer(format!("could not release events: {e}")))?;
        for id in ids {
            stmt.execute(params![id])
                .map_err(|e| CoreError::Buffer(format!("could not release events: {e}")))?;
        }
        Ok(())
    }

    /// Releases everything this process still holds.
    ///
    /// Called on the way out. Without it a sibling invocation waits out the
    /// full lease for rows that are already free.
    pub fn release_all(&self) -> Result<()> {
        self.conn
            .execute(
                "UPDATE outbox SET claimed_by = NULL, claimed_at = NULL WHERE claimed_by = ?1",
                params![self.token],
            )
            .map_err(|e| CoreError::Buffer(format!("could not release events: {e}")))?;
        Ok(())
    }

    /// Reclaims rows whose holder died without releasing them.
    ///
    /// This can cause a re-send: a process that delivered a batch and died
    /// before deleting the rows leaves them claimed, and whoever sweeps them
    /// sends them again. That is intended, and it is safe only because the
    /// stored payload — including its timestamp — is resent byte for byte, so
    /// the server recognises the duplicate and reports `inserted: false`.
    pub fn sweep_expired(&self) -> Result<usize> {
        let n = self
            .conn
            .execute(
                "UPDATE outbox SET claimed_by = NULL, claimed_at = NULL \
                  WHERE claimed_at IS NOT NULL AND claimed_at < unixepoch() - ?1",
                params![LEASE_SECONDS],
            )
            .map_err(|e| CoreError::Buffer(format!("could not reclaim stale events: {e}")))?;
        Ok(n)
    }

    /// Drops events too old for the server to accept, and trims the buffer to
    /// its size bounds.
    ///
    /// Returns how many were discarded. Never silent: the caller reports the
    /// count to stderr, and the run's terminal event carries it into the chain
    /// so the gap is visible to whoever reads the run later.
    pub fn evict(&self) -> Result<u64> {
        let mut dropped = self
            .conn
            .execute(
                "DELETE FROM outbox WHERE created_at < unixepoch() - ?1",
                params![MAX_AGE_SECONDS],
            )
            .map_err(|e| CoreError::Buffer(format!("could not evict expired events: {e}")))?
            as u64;

        dropped += self.trim_to_bounds()?;

        if dropped > 0 {
            self.add_dropped(dropped)?;
        }
        Ok(dropped)
    }

    /// Enforces the size bounds by discarding the oldest `log` rows.
    ///
    /// Lifecycle events are never evicted. They are tiny, at most a few per
    /// run, and they are the skeleton that makes a run legible at all — losing
    /// them to a flood of log lines would leave runs that appear never to have
    /// started or ended.
    fn trim_to_bounds(&self) -> Result<u64> {
        let (rows, bytes): (i64, i64) = self
            .conn
            .query_row(
                "SELECT count(*), coalesce(sum(byte_len), 0) FROM outbox",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| CoreError::Buffer(format!("could not measure the buffer: {e}")))?;

        if rows <= MAX_ROWS && bytes <= MAX_BYTES {
            return Ok(0);
        }

        let over_rows = (rows - MAX_ROWS).max(0);

        // Deleting oldest-first until the byte total is back under the ceiling
        // needs a running sum, which is what the window function gives us.
        let n = self
            .conn
            .execute(
                "DELETE FROM outbox WHERE status = ?1 AND id IN ( \
                   SELECT id FROM ( \
                     SELECT id, \
                            row_number() OVER (ORDER BY id) AS rank, \
                            sum(byte_len) OVER (ORDER BY id DESC \
                                ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS tail_bytes \
                       FROM outbox WHERE status = ?1 \
                   ) WHERE rank <= ?2 OR tail_bytes > ?3 \
                 )",
                params![LOG, over_rows, MAX_BYTES],
            )
            .map_err(|e| CoreError::Buffer(format!("could not trim the buffer: {e}")))?;

        Ok(n as u64)
    }

    pub fn pending(&self) -> Result<i64> {
        self.conn
            .query_row("SELECT count(*) FROM outbox", [], |row| row.get(0))
            .map_err(|e| CoreError::Buffer(format!("could not measure the buffer: {e}")))
    }

    pub fn dropped_events(&self) -> Result<u64> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM meta WHERE key = ?1",
                params![DROPPED_EVENTS],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| CoreError::Buffer(format!("could not read the buffer counters: {e}")))?;

        Ok(raw.and_then(|v| v.parse().ok()).unwrap_or(0))
    }

    pub fn add_dropped(&self, n: u64) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2) \
                 ON CONFLICT (key) DO UPDATE SET value = CAST( \
                     CAST(value AS INTEGER) + CAST(excluded.value AS INTEGER) AS TEXT)",
                params![DROPPED_EVENTS, n.to_string()],
            )
            .map_err(|e| CoreError::Buffer(format!("could not record dropped events: {e}")))?;
        Ok(())
    }

    /// The raw connection, so the sender's tests can age a row the way this
    /// module's own tests do.
    #[cfg(test)]
    pub(crate) fn connection_for_test(&self) -> &Connection {
        &self.conn
    }

    pub fn get_meta(&self, key: &str) -> Result<Option<String>> {
        self.conn
            .query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|e| CoreError::Buffer(format!("could not read buffer state: {e}")))
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2) \
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(|e| CoreError::Buffer(format!("could not record buffer state: {e}")))?;
        Ok(())
    }
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS outbox (
    id          INTEGER PRIMARY KEY,
    run_id      TEXT    NOT NULL,
    status      TEXT    NOT NULL,
    payload     TEXT    NOT NULL,
    byte_len    INTEGER NOT NULL,
    claimed_by  TEXT,
    claimed_at  INTEGER,
    attempts    INTEGER NOT NULL DEFAULT 0,
    created_at  INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS outbox_available ON outbox (id) WHERE claimed_by IS NULL;

CREATE TABLE IF NOT EXISTS meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
";

fn claim_token() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("OS entropy source unavailable");
    hex::encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{FINISHED, INIT};
    use serde_json::json;

    fn log_event(run: &str, n: u64) -> Event {
        Event::lifecycle("cli", run, n, LOG, json!({}))
    }

    fn insert_aged(buffer: &Buffer, status: &str, age_seconds: i64, byte_len: i64) {
        buffer
            .conn
            .execute(
                "INSERT INTO outbox (run_id, status, payload, byte_len, created_at) \
                 VALUES ('r', ?1, '{}', ?2, unixepoch() - ?3)",
                params![status, byte_len, age_seconds],
            )
            .unwrap();
    }

    #[test]
    fn ack_deletes_exactly_what_was_delivered() {
        let mut buffer = Buffer::in_memory();
        for n in 0..5 {
            buffer.enqueue(&log_event("r", n)).unwrap();
        }

        let claimed = buffer.claim(3).unwrap();
        assert_eq!(claimed.ids.len(), 3);
        buffer.ack(&claimed.ids[..2]).unwrap();
        assert_eq!(buffer.pending().unwrap(), 3);
    }

    #[test]
    fn nack_returns_rows_to_the_queue_and_counts_the_attempt() {
        let mut buffer = Buffer::in_memory();
        buffer.enqueue(&log_event("r", 0)).unwrap();

        let claimed = buffer.claim(10).unwrap();
        assert!(buffer.claim(10).unwrap().is_empty(), "still claimed");

        buffer.nack(&claimed.ids).unwrap();
        assert_eq!(buffer.claim(10).unwrap().ids.len(), 1);

        let attempts: i64 = buffer
            .conn
            .query_row("SELECT attempts FROM outbox", [], |r| r.get(0))
            .unwrap();
        assert_eq!(attempts, 1);
    }

    /// Two invocations of the same wrapped process share one buffer file. If
    /// their claims could overlap, both would send the same events and one
    /// would delete rows the other was still using.
    #[test]
    fn two_holders_never_claim_the_same_row() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        let mut a = Buffer {
            conn,
            token: "aaaa".into(),
        };
        for n in 0..4 {
            a.enqueue(&log_event("r", n)).unwrap();
        }

        let first = a.claim(2).unwrap();
        a.token = "bbbb".into();
        let second = a.claim(10).unwrap();

        assert_eq!(first.ids.len(), 2);
        assert_eq!(second.ids.len(), 2);
        assert!(first.ids.iter().all(|id| !second.ids.contains(id)));
    }

    #[test]
    fn the_sweep_reclaims_past_the_lease_and_not_before() {
        let mut buffer = Buffer::in_memory();
        buffer.enqueue(&log_event("r", 0)).unwrap();
        buffer.claim(10).unwrap();

        assert_eq!(buffer.sweep_expired().unwrap(), 0, "still within the lease");

        buffer
            .conn
            .execute(
                "UPDATE outbox SET claimed_at = unixepoch() - ?1",
                params![LEASE_SECONDS + 1],
            )
            .unwrap();

        assert_eq!(buffer.sweep_expired().unwrap(), 1);
        assert_eq!(buffer.claim(10).unwrap().ids.len(), 1);
    }

    #[test]
    fn release_all_frees_only_this_holders_rows() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        let mut buffer = Buffer {
            conn,
            token: "aaaa".into(),
        };
        for n in 0..4 {
            buffer.enqueue(&log_event("r", n)).unwrap();
        }
        buffer.claim(2).unwrap();
        buffer.token = "bbbb".into();
        buffer.claim(2).unwrap();

        buffer.release_all().unwrap();

        // Only bbbb's two came back.
        let free: i64 = buffer
            .conn
            .query_row(
                "SELECT count(*) FROM outbox WHERE claimed_by IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(free, 2);
    }

    /// Older than the server's acceptance window, so it could never be
    /// delivered — it would sit at the head of the queue rejecting forever.
    #[test]
    fn events_too_old_to_be_accepted_are_evicted() {
        let buffer = Buffer::in_memory();
        insert_aged(&buffer, LOG, MAX_AGE_SECONDS + 10, 10);
        insert_aged(&buffer, LOG, 60, 10);

        assert_eq!(buffer.evict().unwrap(), 1);
        assert_eq!(buffer.pending().unwrap(), 1);
        assert_eq!(buffer.dropped_events().unwrap(), 1);
    }

    /// The one rule that makes a bounded buffer survivable: a flood of log
    /// lines must not take the events that say a run started and ended.
    #[test]
    fn eviction_drops_log_rows_and_never_lifecycle_rows() {
        let buffer = Buffer::in_memory();
        insert_aged(&buffer, INIT, 60, 10);
        for _ in 0..(MAX_ROWS + 50) {
            insert_aged(&buffer, LOG, 60, 10);
        }
        insert_aged(&buffer, FINISHED, 60, 10);

        let dropped = buffer.evict().unwrap();
        assert!(dropped >= 52, "expected the overflow to be trimmed");

        let lifecycle: i64 = buffer
            .conn
            .query_row(
                "SELECT count(*) FROM outbox WHERE status <> 'log'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(lifecycle, 2, "init and finished must survive");
        assert!(buffer.pending().unwrap() <= MAX_ROWS + 2);
    }

    #[test]
    fn the_dropped_counter_accumulates() {
        let buffer = Buffer::in_memory();
        buffer.add_dropped(3).unwrap();
        buffer.add_dropped(4).unwrap();
        assert_eq!(buffer.dropped_events().unwrap(), 7);
    }

    #[test]
    fn claiming_returns_the_payload_exactly_as_stored() {
        let mut buffer = Buffer::in_memory();
        let event = Event::lifecycle("cli", "run-1", 0, INIT, json!({"pid": 9}));
        let expected = serde_json::to_string(&event).unwrap();
        buffer.enqueue(&event).unwrap();

        assert_eq!(buffer.claim(1).unwrap().payloads[0], expected);
    }

    #[test]
    fn meta_round_trips() {
        let buffer = Buffer::in_memory();
        assert_eq!(buffer.get_meta("offset").unwrap(), None);
        buffer.set_meta("offset", "42").unwrap();
        buffer.set_meta("offset", "43").unwrap();
        assert_eq!(buffer.get_meta("offset").unwrap().as_deref(), Some("43"));
    }
}
