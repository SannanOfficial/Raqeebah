use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;

pub const INIT: &str = "init";
pub const LOG: &str = "log";
pub const SUCCESS: &str = "success";
pub const FAILURE: &str = "failure";
pub const FINISHED: &str = "finished";

/// The server's per-message ceiling (`MAX_MESSAGE_BYTES` in
/// `crates/server/src/routes/events.rs`). A message over it is rejected with
/// `bad_request`, which is not retryable — so an untruncated line would be a
/// permanent poison pill in the buffer rather than a transient failure.
pub const MAX_MESSAGE_BYTES: usize = 1024 * 1024;

/// Well under the server's `MAX_BATCH_SIZE` of 1000, so the count limit is
/// never the thing that fails.
pub const MAX_BATCH_EVENTS: usize = 100;

/// Half of axum's implicit 2 MiB body cap. No `DefaultBodyLimit` layer is
/// installed on the server, so exceeding it is not a JSON error the client
/// could classify and retry around — it is a bare rejection. The margin covers
/// the `{"events":[…]}` envelope and JSON escaping, which can double a message
/// of control characters.
pub const MAX_BATCH_BYTES: usize = 1024 * 1024;

#[derive(Serialize)]
pub struct Event {
    pub idempotency_key: String,
    pub run_id: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub metadata: Value,
    pub timestamp: DateTime<Utc>,
}

impl Event {
    /// A lifecycle event: no message, and metadata the reader will want.
    pub fn lifecycle(
        namespace: &str,
        run_id: &str,
        sequence: u64,
        status: &str,
        metadata: Value,
    ) -> Self {
        Event {
            idempotency_key: idempotency_key(namespace, sequence),
            run_id: run_id.to_string(),
            status: status.to_string(),
            message: None,
            metadata,
            timestamp: Utc::now(),
        }
    }

    /// An event carrying text.
    ///
    /// The message is truncated to the server's ceiling here rather than left
    /// to the caller, because an oversized message is not a transient failure —
    /// it is `bad_request`, which is not retryable, and it would sit at the head
    /// of the queue forever. When that happens the metadata says so, because a
    /// truncated message is still evidence but is no longer a faithful copy.
    pub fn message(
        namespace: &str,
        run_id: &str,
        sequence: u64,
        status: &str,
        message: String,
        metadata: Value,
    ) -> Self {
        let mut metadata = match metadata {
            Value::Object(map) => map,
            _ => serde_json::Map::new(),
        };

        let original = message.len();
        let message = truncate(message, MAX_MESSAGE_BYTES);
        if message.len() < original {
            metadata.insert("truncated".into(), Value::Bool(true));
            metadata.insert("original_bytes".into(), Value::from(original));
        }

        Event {
            idempotency_key: idempotency_key(namespace, sequence),
            run_id: run_id.to_string(),
            status: status.to_string(),
            message: Some(message),
            metadata: Value::Object(metadata),
            timestamp: Utc::now(),
        }
    }
}

/// `UNIQUE (run_id, idempotency_key, timestamp)` is already scoped by run, so a
/// per-run counter is sufficient and costs no entropy call per line — which
/// matters at high line rates.
///
/// The namespace is the caller's — `cli` for the wrapper, `sdk` for any SDK
/// (all three of them; two SDKs never share a `run_id`, so they need no
/// namespace of their own). It guards against an SDK inheriting a wrapper's
/// `run_id` and numbering its own events from zero: the two would collide on
/// `(run_id, idempotency_key)` and one side's events would be silently swallowed
/// as duplicates. Nothing on the server reads the prefix; it is purely a
/// client-side convention protecting a shared key space.
pub fn idempotency_key(namespace: &str, sequence: u64) -> String {
    format!("{namespace}.{sequence}")
}

/// Cuts a string to a byte ceiling without splitting a character.
pub fn truncate(mut text: String, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text
}

/// How many of the leading payloads fit in one batch.
///
/// Always at least one. A single event larger than the byte ceiling would
/// otherwise never be selected, and the queue would stall on it forever with
/// nothing in the logs to say why — the failure mode this returns `1` to avoid.
/// Oversized events are handled downstream: the server rejects them, and the
/// sender's bisection isolates and drops them with an explanation.
pub fn pack(byte_lens: &[usize], max_events: usize, max_bytes: usize) -> usize {
    let mut total = 0;
    let mut count = 0;

    for &len in byte_lens.iter().take(max_events) {
        // +1 for the comma separator between array elements.
        let next = total + len + usize::from(count > 0);
        if count > 0 && next > max_bytes {
            break;
        }
        total = next;
        count += 1;
    }

    count.max(1).min(byte_lens.len())
}

/// Builds the batch body from already-serialized payloads.
///
/// The payloads are concatenated as text, never deserialized and re-serialized.
/// `UNIQUE (run_id, idempotency_key, timestamp)` in the events table includes
/// the timestamp, so a retry whose timestamp differs by even its formatting
/// inserts a duplicate instead of being recognised as the same event. Byte
/// identity across attempts is what makes the buffer's crash recovery safe.
pub fn batch_body(payloads: &[String]) -> Vec<u8> {
    let capacity = payloads.iter().map(|p| p.len() + 1).sum::<usize>() + 12;
    let mut body = Vec::with_capacity(capacity);

    body.extend_from_slice(br#"{"events":["#);
    for (i, payload) in payloads.iter().enumerate() {
        if i > 0 {
            body.push(b',');
        }
        body.extend_from_slice(payload.as_bytes());
    }
    body.extend_from_slice(b"]}");
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn packing_stops_at_the_count_limit() {
        let lens = vec![10usize; 500];
        assert_eq!(pack(&lens, MAX_BATCH_EVENTS, MAX_BATCH_BYTES), 100);
    }

    #[test]
    fn packing_stops_at_the_byte_limit_while_under_the_count_limit() {
        // Ten events of 300 bytes against a 1000-byte ceiling: three fit
        // (300 + 1 + 300 + 1 + 300 = 902), a fourth would not.
        let lens = vec![300usize; 10];
        assert_eq!(pack(&lens, 100, 1000), 3);
    }

    /// The wedge this exists to prevent: an event too big for the ceiling must
    /// still be selected, so it reaches the server, gets rejected, and is
    /// isolated — rather than sitting at the head of the queue forever.
    #[test]
    fn a_single_oversized_event_still_ships_alone() {
        assert_eq!(pack(&[5000], 100, 1000), 1);
        // And it does not drag a neighbour along with it.
        assert_eq!(pack(&[5000, 10], 100, 1000), 1);
    }

    #[test]
    fn packing_an_empty_queue_selects_nothing() {
        assert_eq!(pack(&[], 100, 1000), 0);
    }

    #[test]
    fn a_packed_batch_body_stays_within_the_ceiling() {
        let payloads: Vec<String> = (0..50).map(|i| format!("{{\"n\":{i:0>200}}}")).collect();
        let lens: Vec<usize> = payloads.iter().map(|p| p.len()).collect();
        let n = pack(&lens, MAX_BATCH_EVENTS, 2000);
        assert!(batch_body(&payloads[..n]).len() <= 2000 + 12);
    }

    #[test]
    fn the_batch_body_is_the_payloads_verbatim() {
        let body = batch_body(&["{\"a\":1}".into(), "{\"b\":2}".into()]);
        assert_eq!(
            String::from_utf8(body).unwrap(),
            r#"{"events":[{"a":1},{"b":2}]}"#
        );
        assert_eq!(
            String::from_utf8(batch_body(&[])).unwrap(),
            r#"{"events":[]}"#
        );
    }

    #[test]
    fn truncation_cuts_on_a_character_boundary() {
        let cut = truncate("aéé".into(), 3);
        assert_eq!(cut, "aé");
        assert!(cut.is_char_boundary(cut.len()));
    }

    #[test]
    fn an_oversized_message_is_flagged_with_its_original_size() {
        let huge = "x".repeat(MAX_MESSAGE_BYTES + 100);
        let event = Event::message("sdk", "run", 0, LOG, huge, json!({}));
        assert_eq!(event.message.as_ref().unwrap().len(), MAX_MESSAGE_BYTES);
        assert_eq!(event.metadata["truncated"], json!(true));
        assert_eq!(
            event.metadata["original_bytes"],
            json!(MAX_MESSAGE_BYTES + 100)
        );
    }

    /// A message that fits is left alone, and the caller's metadata survives
    /// rather than being replaced by the truncation bookkeeping.
    #[test]
    fn an_ordinary_message_keeps_its_metadata_and_gains_no_flags() {
        let event = Event::message("sdk", "run", 7, LOG, "hello".into(), json!({"a": 1}));
        assert_eq!(event.message.as_deref(), Some("hello"));
        assert_eq!(event.metadata, json!({"a": 1}));
        assert_eq!(event.idempotency_key, "sdk.7");
        assert_eq!(event.status, LOG);
    }

    /// The namespace is what keeps a CLI wrapper and an SDK inside the same
    /// process from numbering into each other's key space.
    #[test]
    fn idempotency_keys_are_unique_within_a_run_and_namespaced() {
        assert_ne!(idempotency_key("cli", 0), idempotency_key("cli", 1));
        assert!(idempotency_key("cli", 0).starts_with("cli."));
        assert_ne!(idempotency_key("cli", 0), idempotency_key("sdk", 0));
    }

    /// The wire shape the server parses. `message` is omitted rather than sent
    /// as null for lifecycle events; both deserialize to `None`, but omitting
    /// keeps lifecycle events small, and there are two per run forever.
    #[test]
    fn the_serialized_event_matches_the_servers_request_shape() {
        let event = Event::lifecycle("cli", "run-1", 0, INIT, json!({"pid": 42}));
        let value: Value = serde_json::from_str(&serde_json::to_string(&event).unwrap()).unwrap();

        assert_eq!(value["idempotency_key"], json!("cli.0"));
        assert_eq!(value["run_id"], json!("run-1"));
        assert_eq!(value["status"], json!("init"));
        assert_eq!(value["metadata"]["pid"], json!(42));
        assert!(value.get("message").is_none());
        assert!(value["timestamp"].as_str().unwrap().contains('T'));
    }
}
