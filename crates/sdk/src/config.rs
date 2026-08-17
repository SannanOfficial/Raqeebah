use raqeebah_core::error::ServerError;
use raqeebah_core::sender::{Reporter, Trouble};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

/// Everything the SDK needs to send as one service.
///
/// Passed in, never read from a file. An application already has its own
/// configuration story — environment, a secrets manager, its own config file —
/// and an SDK that went looking for `~/.config/raqeebah/config.toml` would be
/// competing with it. The CLI reads that file because the CLI is what writes
/// it.
pub struct Config {
    /// Base URL of the Raqeebah server, e.g. `https://logs.internal:3000`.
    pub server: String,
    /// From the dashboard, when the service was registered.
    pub service_id: Uuid,
    /// The `rqb_…` key shown once at registration.
    pub api_key: String,
    /// Where unsent events wait. See [`Buffering`].
    pub buffer: Buffering,
    /// Where delivery problems are reported. Defaults to
    /// [`DefaultReporter`], which uses `tracing` when that feature is on and
    /// stderr otherwise.
    pub reporter: Option<Arc<dyn Reporter>>,
}

impl Config {
    /// The three things with no sensible default, and durable buffering under
    /// `dir`.
    pub fn new(server: impl Into<String>, service_id: Uuid, api_key: impl Into<String>) -> Self {
        Config {
            server: server.into(),
            service_id,
            api_key: api_key.into(),
            buffer: Buffering::Durable(PathBuf::from(".raqeebah")),
            reporter: None,
        }
    }

    pub fn buffer(mut self, buffer: Buffering) -> Self {
        self.buffer = buffer;
        self
    }

    pub fn reporter(mut self, reporter: Arc<dyn Reporter>) -> Self {
        self.reporter = Some(reporter);
        self
    }
}

/// Where events wait between being recorded and being accepted by the server.
pub enum Buffering {
    /// A directory the SDK owns. It writes `{service_id}.db` inside it, and an
    /// outage or a crash delays delivery rather than losing it — the guarantee
    /// the whole design exists for.
    Durable(PathBuf),

    /// No file on disk.
    ///
    /// **Unsent events die with the process.** Anything not yet accepted by the
    /// server when the process ends is gone: not delayed, gone. That includes
    /// everything produced during an outage, and everything still in flight at
    /// a crash.
    ///
    /// This is here because an application may genuinely not be allowed to
    /// write beside itself — a read-only container, a function runtime. It is
    /// not the default, and it should not be chosen to avoid thinking about
    /// where the file goes.
    InMemory,
}

/// The reporter used when the caller supplies none.
///
/// With the `tracing` feature on, delivery problems go through `tracing` at
/// `warn`/`error`, which is where an application's other operational messages
/// already are. Without it, they go to stderr — rude for a library, but the
/// alternative is silence, and a service that has quietly stopped being
/// monitored is worse than one that printed a line about it.
pub struct DefaultReporter;

impl Reporter for DefaultReporter {
    fn buffer_failed(&self, message: &str) {
        report(
            Level::Error,
            &format!(
                "raqeebah: the event buffer failed ({message}); nothing further will be recorded."
            ),
        );
    }

    fn discarded(&self, e: &ServerError) {
        report(
            Level::Warn,
            &format!("raqeebah: the server rejected one event and it was dropped: {e}"),
        );
    }

    fn evicted(&self, count: u64) {
        report(
            Level::Warn,
            &format!(
                "raqeebah: {count} buffered event(s) were too old or too many to keep, \
                 and were discarded."
            ),
        );
    }

    fn failing(&self, trouble: Trouble, message: &str) {
        let text = match trouble {
            Trouble::Throttled => format!(
                "raqeebah: the server is rate limiting this service ({message}); \
                 events are being buffered and will be delivered as it allows."
            ),
            Trouble::Unreachable => {
                format!("raqeebah: cannot reach the server ({message}); events are being buffered.")
            }
        };
        report(Level::Warn, &text);
    }

    fn recovered(&self) {
        report(
            Level::Warn,
            "raqeebah: buffered events are being delivered again.",
        );
    }

    fn fatal(&self, e: &ServerError) {
        report(
            Level::Error,
            &format!(
                "raqeebah: the server rejected this service's credentials ({e}). \
                 Nothing further will be sent, and the buffered events are kept."
            ),
        );
    }

    fn flush_timeout(&self, timeout: Duration) {
        report(
            Level::Warn,
            &format!(
                "raqeebah: {}s flush timeout reached; unsent events stay buffered.",
                timeout.as_secs()
            ),
        );
    }
}

enum Level {
    Warn,
    Error,
}

fn report(level: Level, message: &str) {
    #[cfg(feature = "tracing")]
    match level {
        Level::Warn => tracing::warn!("{message}"),
        Level::Error => tracing::error!("{message}"),
    }

    #[cfg(not(feature = "tracing"))]
    {
        let _ = level;
        eprintln!("{message}");
    }
}
