use crate::config::{Buffering, Config, DefaultReporter};
use crate::error::{Error, Result};
use crate::run::{Run, RunState};
use crate::worker::{self, Handle};
use futures_util::FutureExt;
use raqeebah_core::buffer::Buffer;
use raqeebah_core::credentials::validate_key_shape;
use raqeebah_core::event::{Event, INIT, LOG};
use raqeebah_core::sender::{self, Reporter, SenderHandle};
use raqeebah_core::signing;
use raqeebah_core::transport::{Credential, Transport};
use serde_json::{Value, json};
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const WHOAMI_PATH: &str = "/services/whoami";

/// A connection to a Raqeebah server, for one service.
///
/// Cheap to clone by wrapping in an `Arc` and share across tasks; every method
/// takes `&self`.
///
/// **Call [`flush`](Raqeebah::flush) or [`shutdown`](Raqeebah::shutdown) before
/// the process ends.** `Drop` cannot do it — there is no async in `Drop`, and
/// blocking there would deadlock the runtime it is being dropped on. Without
/// it, events recorded in the last moments wait for the next start (with
/// [`Buffering::Durable`]) or are lost (with [`Buffering::InMemory`]).
pub struct Raqeebah {
    worker: Handle,
    buffer: Arc<Mutex<Buffer>>,
    reporter: Arc<dyn Reporter>,
    sender: Mutex<Option<SenderHandle>>,
    ambient: Arc<RunState>,
}

/// What `connect`'s blocking setup produces.
struct Connected {
    buffer: Buffer,
    transport: Transport,
    credential: Credential,
    /// How many events the opening eviction discarded. Reported once the
    /// caller's `Reporter` exists to hear it.
    evicted: u64,
}

impl Raqeebah {
    /// Opens the buffer, verifies the credentials with the server, and starts
    /// the background threads.
    ///
    /// The credential check is a real request — `POST /services/whoami`, which
    /// reads one indexed row, writes nothing and is charged no rate-limit
    /// budget. It is here because the alternative is that a wrong key looks
    /// like success and only surfaces later as `bad_signature` on a background
    /// thread, where the application never sees it.
    pub async fn connect(config: Config) -> Result<Self> {
        validate_key_shape(&config.api_key)?;

        let reporter: Arc<dyn Reporter> = config
            .reporter
            .clone()
            .unwrap_or_else(|| Arc::new(DefaultReporter));

        let service_id = config.service_id;
        let server = config.server.clone();
        let api_key = config.api_key.clone();
        let buffering = config.buffer;

        // Opening SQLite and the handshake are both blocking, so they happen
        // off whatever runtime called us rather than on it.
        let (tx, rx) = tokio::sync::oneshot::channel();
        std::thread::Builder::new()
            .name("raqeebah-connect".into())
            .spawn(move || {
                let _ = tx.send(setup(&server, service_id, &api_key, buffering));
            })
            .map_err(|e| Error::Config(format!("could not start the setup thread: {e}")))?;

        let Connected {
            buffer,
            transport,
            credential,
            evicted,
        } = rx.await.map_err(|_| {
            Error::Config("the Raqeebah setup thread stopped unexpectedly".into())
        })??;

        // Said now rather than inside `setup`, which runs before the caller's
        // reporter is reachable. Dropped events are never silent, and the
        // opening eviction is the one place they are dropped before the
        // application has done anything at all.
        if evicted > 0 {
            reporter.evicted(evicted);
        }

        let buffer = Arc::new(Mutex::new(buffer));
        let (worker, _thread) = worker::spawn(buffer.clone());
        let sender = sender::spawn(buffer.clone(), transport, credential, reporter.clone());

        let raqeebah = Raqeebah {
            worker,
            buffer,
            reporter,
            sender: Mutex::new(Some(sender)),
            ambient: Arc::new(RunState::new()),
        };

        // The ambient run gets an `init` and no terminal event. A process that
        // is still running has not succeeded or failed, and `open` is the
        // honest reading — see the server's outcome rollup.
        let event = raqeebah.ambient.lifecycle(
            INIT,
            json!({
                "pid": std::process::id(),
                "sdk": "rust",
                "version": env!("CARGO_PKG_VERSION"),
            }),
        );
        record(&raqeebah.worker, event).await?;

        Ok(raqeebah)
    }

    /// The id of the ambient run — the one bare [`log`](Raqeebah::log) calls
    /// and the logging hooks attach to.
    pub fn run_id(&self) -> &str {
        &self.ambient.run_id
    }

    /// Records a line against the ambient run.
    ///
    /// Returns once the event is committed to the buffer, not once it reaches
    /// the server. Delivery happens on a background thread and its troubles go
    /// to the [`Reporter`], because a logging call is the wrong place to learn
    /// that a monitoring server is down.
    pub async fn log(&self, message: impl Into<String>) -> Result<()> {
        self.log_with(message, json!({})).await
    }

    /// Records a line with structured metadata beside it.
    pub async fn log_with(&self, message: impl Into<String>, metadata: Value) -> Result<()> {
        let event = self.ambient.message(LOG, message.into(), metadata);
        record(&self.worker, event).await
    }

    /// Records an arbitrary event against the ambient run.
    ///
    /// The escape hatch: anything the shaped methods do not cover. `status`
    /// must be one the server accepts — `init`, `log`, `success`, `failure` or
    /// `finished` — and anything else is rejected as `bad_request` and dropped.
    pub async fn event(
        &self,
        status: &str,
        message: Option<String>,
        metadata: Value,
    ) -> Result<()> {
        let event = match message {
            Some(message) => self.ambient.message(status, message, metadata),
            None => self.ambient.lifecycle(status, metadata),
        };
        record(&self.worker, event).await
    }

    /// Starts a run and announces it.
    ///
    /// `name` is carried in the init event's metadata. The server has no
    /// run-name column — a run is identified by its id — but metadata is
    /// searchable, so this is where a readable label belongs.
    pub async fn run(&self, name: impl Into<String>) -> Result<Run> {
        let state = Arc::new(RunState::new());
        let event = state.lifecycle(INIT, json!({ "name": name.into(), "sdk": "rust" }));
        record(&self.worker, event).await?;

        Ok(Run {
            state,
            worker: self.worker.clone(),
        })
    }

    /// Runs a future as a tracked run: `init` before, `success` or `failure`
    /// after.
    ///
    /// The future's own `Result` is returned untouched. Raqeebah is watching
    /// the work, not participating in it, so a recording failure never becomes
    /// the caller's failure and the error type stays the caller's own — those
    /// problems go to the [`Reporter`].
    ///
    /// A panic is recorded as a failure and then re-raised unchanged, so the
    /// application's behaviour is exactly what it would have been. Note this
    /// relies on unwinding: under `panic = "abort"` the process is gone before
    /// anything can be recorded.
    pub async fn track<T, E, F>(&self, name: impl Into<String>, fut: F) -> std::result::Result<T, E>
    where
        F: Future<Output = std::result::Result<T, E>>,
        E: std::fmt::Display,
    {
        // If the run cannot be started, the work still has to happen. Losing
        // the record is bad; refusing to do the job because of it is worse.
        let run = self.run(name).await.ok();

        match AssertUnwindSafe(fut).catch_unwind().await {
            Ok(Ok(value)) => {
                if let Some(run) = run {
                    let _ = run.success().await;
                }
                Ok(value)
            }
            Ok(Err(e)) => {
                if let Some(run) = run {
                    let _ = run.failure(e.to_string()).await;
                }
                Err(e)
            }
            Err(panic) => {
                if let Some(run) = run {
                    let _ = run
                        .failure_with(describe_panic(&panic), json!({ "panicked": true }))
                        .await;
                }
                std::panic::resume_unwind(panic)
            }
        }
    }

    /// Waits for everything recorded so far to reach the server.
    ///
    /// Repeatable — the sender keeps running afterwards. Bounded by `timeout`,
    /// because a process must not hang on its way out because the monitoring
    /// server is down; what is still buffered stays buffered.
    pub async fn flush(&self, timeout: Duration) -> Result<()> {
        self.worker
            .flush(timeout)
            .await
            .unwrap_or(Err(Error::Disconnected))
    }

    /// Flushes, then stops the sender.
    ///
    /// Takes `&self` rather than `self` because a logging hook installed
    /// globally holds an `Arc<Raqeebah>` that never drops — a consuming
    /// `shutdown` would be impossible to call in exactly the setup the hooks
    /// are for. Calling it twice is harmless; the second call finds nothing
    /// left to stop.
    pub async fn shutdown(&self, timeout: Duration) -> Result<()> {
        let outcome = self.flush(timeout).await;

        if let Ok(mut sender) = self.sender.lock()
            && let Some(sender) = sender.take()
        {
            sender.flush_and_join(timeout);
        }

        // Only once the sender has stopped, so nothing is released out from
        // under a request still in flight. Anything left claimed here is
        // whatever the flush ran out of time for, and leaving it claimed would
        // make the next start wait out the full two-minute lease before it could
        // send events that are free right now.
        if let Ok(buffer) = self.buffer.lock() {
            let _ = buffer.release_all();
        }

        outcome
    }
}

/// The last word on unsent events.
///
/// `Drop` cannot flush — `flush` is async, and blocking here would deadlock the
/// runtime being dropped on. So it does the only useful thing left: says that
/// events are being abandoned, rather than letting them disappear quietly.
impl Drop for Raqeebah {
    fn drop(&mut self) {
        let taken = self.sender.lock().ok().and_then(|mut s| s.take());
        if taken.is_none() {
            // Already shut down cleanly.
            return;
        }

        if let Ok(buffer) = self.buffer.lock()
            && let Ok(pending) = buffer.pending()
            && pending > 0
        {
            self.reporter.buffer_failed(&format!(
                "dropped with {pending} event(s) unsent — call flush() or shutdown() before exit"
            ));
        }
    }
}

/// Sends an event to the worker and waits for it to be committed.
pub(crate) async fn record(worker: &Handle, event: Event) -> Result<()> {
    worker
        .record(event)
        .await
        .unwrap_or(Err(Error::Disconnected))
}

/// The blocking half of `connect`.
fn setup(
    server: &str,
    service_id: uuid::Uuid,
    api_key: &str,
    buffering: Buffering,
) -> Result<Connected> {
    let buffer = match buffering {
        Buffering::Durable(dir) => Buffer::open(&dir, service_id)?,
        Buffering::InMemory => Buffer::in_memory(),
    };

    // The same two calls the CLI makes the moment it opens the buffer
    // (`crates/cli/src/run.rs`), and for the same reasons.
    //
    // The sweep reclaims rows a previous run claimed and died holding. Without
    // it those events are buffered, durable, and never sent again — the one
    // failure the durable buffer exists to prevent, arrived at by a different
    // road. It can cause a re-send, which is safe: the payload goes back byte
    // for byte, timestamp included, so the server recognises the duplicate.
    //
    // The eviction drops rows already too old for the server's 90-day window.
    // They would be refused as `bad_request`, which is not retryable, so each
    // one is a poison pill at the head of the queue until it is gone.
    let evicted = buffer.sweep_expired().and_then(|_| buffer.evict())?;

    let transport = Transport::new(server);
    let credential = Credential {
        service_id,
        hmac_key: signing::hmac_key(api_key),
    };

    // `{}` is the smallest body that parses, and there must be one because the
    // signature covers it.
    transport.post_signed::<Value>(WHOAMI_PATH, &credential, b"{}")?;

    Ok(Connected {
        buffer,
        transport,
        credential,
        evicted,
    })
}

#[cfg(test)]
impl Raqeebah {
    /// A client with an in-memory buffer and no sender.
    ///
    /// No sender means nothing drains the buffer, so a test can read back
    /// exactly what was recorded — which is the thing worth asserting. The
    /// ambient `init` is emitted here as `connect` does it, so the shape of a
    /// session under test matches the real one.
    async fn for_test() -> Self {
        let buffer = Arc::new(Mutex::new(Buffer::in_memory()));
        let (worker, _thread) = worker::spawn(buffer.clone());

        let raqeebah = Raqeebah {
            worker,
            buffer,
            reporter: Arc::new(DefaultReporter),
            sender: Mutex::new(None),
            ambient: Arc::new(RunState::new()),
        };

        let event = raqeebah.ambient.lifecycle(
            INIT,
            json!({ "pid": std::process::id(), "sdk": "rust", "version": "test" }),
        );
        record(&raqeebah.worker, event).await.unwrap();

        raqeebah
    }

    /// Everything recorded so far, in order.
    fn recorded(&self) -> Vec<Value> {
        let mut buffer = self.buffer.lock().unwrap();
        buffer
            .claim(10_000)
            .unwrap()
            .payloads
            .iter()
            .map(|p| serde_json::from_str(p).unwrap())
            .collect()
    }
}

fn describe_panic(panic: &Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = panic.downcast_ref::<&'static str>() {
        format!("panicked: {s}")
    } else if let Some(s) = panic.downcast_ref::<String>() {
        format!("panicked: {s}")
    } else {
        "panicked".to_string()
    }
}

/// The logging hooks, which record against the ambient run.
#[cfg(any(feature = "tracing", feature = "log"))]
impl Raqeebah {
    pub(crate) fn ambient(&self) -> &Arc<RunState> {
        &self.ambient
    }

    pub(crate) fn worker(&self) -> &Handle {
        &self.worker
    }
}

#[cfg(feature = "tracing")]
impl Raqeebah {
    /// A `tracing_subscriber` layer capturing every event through it.
    ///
    /// Takes `&Arc<Self>` because a subscriber is installed for the life of
    /// the process and has to keep the connection alive.
    pub fn tracing_layer(self: &Arc<Self>) -> crate::hooks::tracing::Layer {
        crate::hooks::tracing::Layer::new(self.clone())
    }
}

#[cfg(feature = "log")]
impl Raqeebah {
    /// A `log::Log` implementation capturing every record through it.
    pub fn logger(self: &Arc<Self>) -> crate::hooks::log::Logger {
        crate::hooks::log::Logger::new(self.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ambient run is announced once and never ended.
    ///
    /// A process that is still running has not succeeded or failed, and the
    /// server reports a run with no terminal event as `open`. Emitting
    /// `success` at shutdown would be asserting an outcome nobody measured.
    #[tokio::test]
    async fn connecting_announces_the_ambient_run_and_never_ends_it() {
        let raqeebah = Raqeebah::for_test().await;
        raqeebah.log("one").await.unwrap();
        raqeebah.flush(Duration::from_millis(50)).await.ok();

        let events = raqeebah.recorded();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0]["status"], "init");
        assert_eq!(events[0]["run_id"], raqeebah.run_id());
        assert_eq!(events[0]["metadata"]["sdk"], "rust");
        assert_eq!(events[1]["status"], "log");
        assert_eq!(events[1]["run_id"], raqeebah.run_id());

        assert!(
            !events.iter().any(|e| e["status"] == "success"
                || e["status"] == "failure"
                || e["status"] == "finished"),
            "the ambient run must be left open"
        );
    }

    /// The namespace that keeps SDK keys out of the CLI's key space when both
    /// are running in the same process.
    #[tokio::test]
    async fn events_are_numbered_in_the_sdk_namespace() {
        let raqeebah = Raqeebah::for_test().await;
        raqeebah.log("a").await.unwrap();
        raqeebah.log("b").await.unwrap();

        let keys: Vec<String> = raqeebah
            .recorded()
            .iter()
            .map(|e| e["idempotency_key"].as_str().unwrap().to_string())
            .collect();

        assert_eq!(keys, ["sdk.0", "sdk.1", "sdk.2"]);
    }

    #[tokio::test]
    async fn a_run_is_announced_with_its_name_and_ends_as_a_success() {
        let raqeebah = Raqeebah::for_test().await;

        let run = raqeebah.run("nightly-report").await.unwrap();
        let run_id = run.id().to_string();
        run.log("fetching rows").await.unwrap();
        run.success().await.unwrap();

        let events = raqeebah.recorded();
        let mine: Vec<&Value> = events.iter().filter(|e| e["run_id"] == run_id).collect();

        assert_eq!(mine.len(), 3);
        assert_eq!(mine[0]["status"], "init");
        assert_eq!(mine[0]["metadata"]["name"], "nightly-report");
        assert_eq!(mine[1]["status"], "log");
        assert_eq!(mine[2]["status"], "success");

        // A run numbers from zero independently of the ambient run, which is
        // safe because the run id is a fresh UUID.
        assert_eq!(mine[0]["idempotency_key"], "sdk.0");
        assert_eq!(mine[2]["idempotency_key"], "sdk.2");
        assert_ne!(run_id, raqeebah.run_id());
    }

    /// `track` must return the caller's value untouched — it is watching the
    /// work, not participating in it.
    #[tokio::test]
    async fn track_records_success_and_returns_the_callers_value() {
        let raqeebah = Raqeebah::for_test().await;

        let value: Result<i32> = raqeebah.track("job", async { Ok(42) }).await;
        assert_eq!(value.unwrap(), 42);

        let events = raqeebah.recorded();
        assert_eq!(events.last().unwrap()["status"], "success");
    }

    #[tokio::test]
    async fn track_records_failure_and_returns_the_callers_error() {
        let raqeebah = Raqeebah::for_test().await;

        let outcome: std::result::Result<(), String> = raqeebah
            .track("job", async { Err("gateway timeout".to_string()) })
            .await;
        assert_eq!(outcome.unwrap_err(), "gateway timeout");

        let events = raqeebah.recorded();
        let terminal = events.last().unwrap();
        assert_eq!(terminal["status"], "failure");
        // The reason goes in `message`, so ordinary message search finds it.
        assert_eq!(terminal["message"], "gateway timeout");
    }

    /// A panic is recorded and then re-raised unchanged. Raqeebah observes the
    /// panic; it must not swallow it, or the application's behaviour under
    /// monitoring would differ from its behaviour without.
    #[tokio::test]
    async fn track_records_a_panic_and_re_raises_it() {
        let raqeebah = Raqeebah::for_test().await;

        let work = async {
            panic!("the wheels came off");
            // Gives the block a concrete output type; never reached.
            #[allow(unreachable_code)]
            Ok::<(), String>(())
        };

        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let outcome = AssertUnwindSafe(raqeebah.track("job", work))
            .catch_unwind()
            .await;
        std::panic::set_hook(previous);

        assert!(outcome.is_err(), "the panic must reach the caller");

        let events = raqeebah.recorded();
        let terminal = events.last().unwrap();
        assert_eq!(terminal["status"], "failure");
        assert_eq!(terminal["metadata"]["panicked"], true);
        assert!(
            terminal["message"]
                .as_str()
                .unwrap()
                .contains("the wheels came off")
        );
    }

    /// The promise `log().await` makes. If it returned before the commit, a
    /// crash in the next instant would lose an event the caller was told was
    /// safe — which is the failure the durable buffer exists to prevent.
    #[tokio::test]
    async fn log_returns_only_once_the_event_is_committed() {
        let raqeebah = Raqeebah::for_test().await;
        raqeebah.log("committed?").await.unwrap();

        // No sleep, no polling: if the await resolved, the row is there.
        let pending = raqeebah.buffer.lock().unwrap().pending().unwrap();
        assert_eq!(pending, 2, "init and the log line must both be committed");
    }

    #[tokio::test]
    async fn flushing_an_empty_buffer_returns_at_once() {
        let raqeebah = Raqeebah::for_test().await;
        raqeebah.recorded(); // claims the ambient init, leaving nothing pending
        raqeebah.buffer.lock().unwrap().ack(&[1]).unwrap();

        raqeebah.flush(Duration::from_secs(5)).await.unwrap();
    }

    /// With no sender draining it, a flush cannot succeed — and must give up
    /// on time rather than hang, saying how much is still waiting.
    #[tokio::test]
    async fn a_flush_that_cannot_drain_times_out_and_says_what_is_left() {
        let raqeebah = Raqeebah::for_test().await;
        raqeebah.log("stuck").await.unwrap();

        match raqeebah.flush(Duration::from_millis(100)).await {
            Err(Error::FlushTimeout { pending }) => assert_eq!(pending, 2),
            other => panic!("expected a flush timeout, got {other:?}"),
        }
    }

    /// An event too large for the server is truncated before it is buffered,
    /// not after it is rejected — `bad_request` is not retryable, so an
    /// untruncated message would sit at the head of the queue forever.
    #[tokio::test]
    async fn an_oversized_message_is_truncated_before_it_is_buffered() {
        use raqeebah_core::event::MAX_MESSAGE_BYTES;

        let raqeebah = Raqeebah::for_test().await;
        raqeebah
            .log("x".repeat(MAX_MESSAGE_BYTES + 50))
            .await
            .unwrap();

        let events = raqeebah.recorded();
        let logged = events.last().unwrap();
        assert_eq!(logged["message"].as_str().unwrap().len(), MAX_MESSAGE_BYTES);
        assert_eq!(logged["metadata"]["truncated"], true);
    }
}
