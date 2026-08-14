//! The CLI's event constructors.
//!
//! The shape of an event, the batching limits and the wire serialization all
//! live in `raqeebah_core::event`. What stays here is the part that is a
//! collector's concern rather than a sender's: turning a line out of a byte
//! stream into an event, and pinning this front end's idempotency namespace.
//!
//! An SDK is handed a message and never splits a byte stream, which is why
//! `lines.rs` did not move with the rest.

use crate::lines::Line;
pub use raqeebah_core::event::{Event, FINISHED, INIT, LOG, SUCCESS};
use serde_json::{Map, Value, json};

/// Distinguishes this front end's keys from an SDK's inside the same run. See
/// `raqeebah_core::event::idempotency_key`.
const NAMESPACE: &str = "cli";

/// A lifecycle event: no message, and metadata the reader will want.
pub fn lifecycle(run_id: &str, sequence: u64, status: &str, metadata: Value) -> Event {
    Event::lifecycle(NAMESPACE, run_id, sequence, status, metadata)
}

/// One captured line.
///
/// Everything the splitter had to do to the bytes is recorded in metadata.
/// A line that was truncated, re-encoded or cut at a fragment bound is
/// still evidence, but it is no longer a faithful copy, and the record has
/// to say which.
pub fn from_line(run_id: &str, sequence: u64, line: Line) -> Event {
    let mut metadata = Map::new();
    if line.lossy {
        metadata.insert("lossy".into(), json!(true));
    }
    if line.split {
        metadata.insert("split".into(), json!(true));
    }
    if line.unterminated {
        metadata.insert("unterminated".into(), json!(true));
    }

    // `Event::message` records the truncation flags itself, so this passes the
    // splitter's metadata through and lets it add to the same object.
    Event::message(
        NAMESPACE,
        run_id,
        sequence,
        LOG,
        line.text,
        Value::Object(metadata),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use raqeebah_core::event::{MAX_MESSAGE_BYTES, truncate};

    fn line(text: &str) -> Line {
        Line {
            text: text.into(),
            lossy: false,
            split: false,
            unterminated: false,
        }
    }

    #[test]
    fn truncation_cuts_on_a_character_boundary_and_says_so() {
        // 'é' is two bytes, so a ceiling of 3 must cut back to 2.
        let long = "aé".repeat(10);
        let event = from_line("run", 0, line(&long));
        let message = event.message.unwrap();
        assert!(message.len() <= long.len());

        let cut = truncate("aéé".into(), 3);
        assert_eq!(cut, "aé");
        assert!(cut.is_char_boundary(cut.len()));
    }

    #[test]
    fn an_oversized_message_is_flagged_with_its_original_size() {
        let huge = "x".repeat(MAX_MESSAGE_BYTES + 100);
        let event = from_line("run", 0, line(&huge));
        assert_eq!(event.message.as_ref().unwrap().len(), MAX_MESSAGE_BYTES);
        assert_eq!(event.metadata["truncated"], json!(true));
        assert_eq!(
            event.metadata["original_bytes"],
            json!(MAX_MESSAGE_BYTES + 100)
        );
    }

    #[test]
    fn an_ordinary_line_carries_no_metadata_flags() {
        let event = from_line("run", 7, line("hello"));
        assert_eq!(event.metadata, json!({}));
        assert_eq!(event.idempotency_key, "cli.7");
        assert_eq!(event.status, LOG);
    }

    #[test]
    fn splitter_flags_reach_the_event() {
        let event = from_line(
            "run",
            0,
            Line {
                text: "x".into(),
                lossy: true,
                split: true,
                unterminated: true,
            },
        );
        assert_eq!(event.metadata["lossy"], json!(true));
        assert_eq!(event.metadata["split"], json!(true));
        assert_eq!(event.metadata["unterminated"], json!(true));
    }

    /// The namespace this front end owns, asserted here because `run.rs` and
    /// `watch.rs` depend on it being distinct from an SDK's.
    #[test]
    fn lifecycle_events_carry_the_cli_namespace() {
        let event = lifecycle("run-1", 0, INIT, json!({"pid": 42}));
        assert_eq!(event.idempotency_key, "cli.0");
        assert_eq!(event.status, INIT);
        assert!(event.message.is_none());
    }
}
