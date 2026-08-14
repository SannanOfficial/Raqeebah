use crate::error::Result;
use crate::worker::Handle;
use raqeebah_core::event::{Event, FAILURE, LOG, SUCCESS};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// This front end's idempotency namespace. See
/// `raqeebah_core::event::idempotency_key` for why it exists.
pub(crate) const NAMESPACE: &str = "sdk";

/// The identity and event numbering of one run.
pub(crate) struct RunState {
    pub(crate) run_id: String,
    sequence: AtomicU64,
}

impl RunState {
    /// A fresh run.
    ///
    /// The id is a UUID and must stay one: `one_lifecycle_event_per_run` in the
    /// schema is keyed on `run_id` alone and is *not* scoped by `service_id`,
    /// so two services choosing the same readable name at the same instant
    /// would silently see each other's lifecycle events deduplicated away.
    pub(crate) fn new() -> Self {
        RunState {
            run_id: uuid::Uuid::new_v4().to_string(),
            sequence: AtomicU64::new(0),
        }
    }

    pub(crate) fn next(&self) -> u64 {
        self.sequence.fetch_add(1, Ordering::SeqCst)
    }

    pub(crate) fn lifecycle(&self, status: &str, metadata: Value) -> Event {
        Event::lifecycle(NAMESPACE, &self.run_id, self.next(), status, metadata)
    }

    pub(crate) fn message(&self, status: &str, message: String, metadata: Value) -> Event {
        Event::message(
            NAMESPACE,
            &self.run_id,
            self.next(),
            status,
            message,
            metadata,
        )
    }
}

/// One execution, from `init` to its terminal event.
///
/// Dropping a `Run` without calling [`success`](Run::success) or
/// [`failure`](Run::failure) leaves it open, and open is a legitimate state —
/// the server's rollup reports such a run as `open` rather than guessing. What
/// it must not do is report a made-up outcome.
pub struct Run {
    pub(crate) state: Arc<RunState>,
    pub(crate) worker: Handle,
}

impl Run {
    /// The run id, as it appears in the dashboard.
    pub fn id(&self) -> &str {
        &self.state.run_id
    }

    /// Records a line against this run.
    pub async fn log(&self, message: impl Into<String>) -> Result<()> {
        self.log_with(message, json!({})).await
    }

    /// Records a line with structured metadata beside it.
    pub async fn log_with(&self, message: impl Into<String>, metadata: Value) -> Result<()> {
        let event = self.state.message(LOG, message.into(), metadata);
        crate::client::record(&self.worker, event).await
    }

    /// Ends the run as a success.
    ///
    /// An SDK may assert this outright, unlike the CLI: it knows what it was
    /// measuring, where a wrapper only knows an exit code.
    pub async fn success(self) -> Result<()> {
        self.finish(SUCCESS, None, json!({})).await
    }

    /// Ends the run as a failure, with a reason a reader can act on.
    pub async fn failure(self, reason: impl Into<String>) -> Result<()> {
        self.finish(FAILURE, Some(reason.into()), json!({})).await
    }

    /// Ends the run as a failure, carrying metadata as well as a reason.
    pub async fn failure_with(self, reason: impl Into<String>, metadata: Value) -> Result<()> {
        self.finish(FAILURE, Some(reason.into()), metadata).await
    }

    async fn finish(self, status: &str, reason: Option<String>, metadata: Value) -> Result<()> {
        let event = match reason {
            // The reason goes in `message` rather than metadata so it is
            // reachable by ordinary message search, which is where someone
            // looking for a failure will start.
            Some(reason) => self.state.message(status, reason, metadata),
            None => self.state.lifecycle(status, metadata),
        };
        crate::client::record(&self.worker, event).await
    }
}
