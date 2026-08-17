//! Where delivery problems go, and where events wait meanwhile.
//!
//! ```text
//! cargo run -p raqeebah-sdk --example delivery_health
//! ```
//!
//! Nothing in this file is about whether a `log` call succeeded — those return
//! as soon as the event is committed to the buffer, and they almost always
//! succeed. This is about the other half: a background thread trying to hand
//! those events to a server that may be slow, throttling, or gone.
//!
//! To see the interesting callbacks, stop the server while this is running, or
//! point `RAQEEBAH_SERVER` at a port with nothing on it.

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use raqeebah_sdk::{Buffering, Error, Raqeebah, Reporter, ServerError, Trouble};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let reporter = Arc::new(Printer::default());

    // Where unsent events wait. `Durable` is the default and the reason the
    // whole design exists: an outage or a crash delays delivery rather than
    // losing it. The SDK writes `{service_id}.db` inside this directory.
    let buffering = Buffering::Durable("target/raqeebah-example".into());

    // `Buffering::InMemory` is the other choice, for a process that genuinely
    // may not write beside itself — a read-only container, a function runtime.
    // It costs the guarantee outright: unsent events die with the process, not
    // delayed but gone. It is not a way to avoid deciding where the file goes.
    let _ = Buffering::InMemory;

    let raqeebah = Raqeebah::connect(
        common::config_with(buffering).reporter(reporter.clone() as Arc<dyn Reporter>),
    )
    .await?;

    for n in 1..=200 {
        raqeebah.log(format!("event {n} of 200")).await?;
    }

    // A deliberately impatient flush. It is bounded on purpose: a process must
    // not hang on its way out because the monitoring server is down, so what
    // has not drained stays buffered and goes out on the next start.
    match raqeebah.flush(Duration::from_millis(50)).await {
        Ok(()) => println!("everything drained within 50ms"),
        Err(Error::FlushTimeout { pending }) => {
            println!("50ms was not enough; {pending} event(s) are still buffered and will keep");
        }
        Err(e) => println!("flush failed: {e}"),
    }

    // `flush` is repeatable — the sender keeps running after it. `shutdown`
    // flushes and then stops the sender, and calling it twice is harmless.
    raqeebah.shutdown(Duration::from_secs(10)).await?;

    println!("{} delivery problem(s) reported", reporter.seen());
    Ok(())
}

/// A `Reporter` that says everything out loud.
///
/// The default is [`DefaultReporter`](raqeebah_sdk::DefaultReporter), which
/// routes through `tracing` when that feature is on and stderr otherwise. An
/// application with its own operational channel — a metric, an alert, a
/// dead-man's switch — supplies one of these instead.
///
/// Every method takes `&self` and is called from the sender thread while the
/// application runs, so none of them may block on a lock the application might
/// be holding. Printing and bumping a counter are both fine.
#[derive(Default)]
struct Printer {
    problems: AtomicUsize,
}

impl Printer {
    fn seen(&self) -> usize {
        self.problems.load(Ordering::Relaxed)
    }

    fn note(&self, message: String) {
        self.problems.fetch_add(1, Ordering::Relaxed);
        println!("[raqeebah] {message}");
    }
}

impl Reporter for Printer {
    /// The buffer itself failed — a full disk, a permissions change. The sender
    /// stops after this, and nothing further is recorded.
    fn buffer_failed(&self, message: &str) {
        self.note(format!("the buffer failed: {message}"));
    }

    /// One event the server will never accept, dropped so the queue can move.
    /// The alternative is a single malformed event wedging everything behind
    /// it.
    fn discarded(&self, e: &ServerError) {
        self.note(format!("dropped one event the server refused: {e}"));
    }

    /// Events dropped to keep the buffer inside its age and size bounds — not a
    /// failure, but it costs events, so it is never silent.
    fn evicted(&self, count: u64) {
        self.note(format!(
            "{count} event(s) evicted to keep the buffer bounded"
        ));
    }

    /// Delivery has started failing. Called once per episode, not per attempt,
    /// so this is safe to page on.
    fn failing(&self, trouble: Trouble, message: &str) {
        let what = match trouble {
            // "Too fast", not "wrong". Events stay buffered and go out as the
            // bucket refills, so a throttled sender is still lossless.
            Trouble::Throttled => "the server is throttling this service",
            Trouble::Unreachable => "the server cannot be reached",
        };
        self.note(format!("{what}: {message}"));
    }

    /// The other end of `failing`, after a quiet period.
    fn recovered(&self) {
        self.note("buffered events are being delivered again".into());
    }

    /// The credential was refused. No amount of retrying fixes a wrong or
    /// revoked key, so the sender stops and the buffered events are kept.
    fn fatal(&self, e: &ServerError) {
        self.note(format!("this service's credentials were rejected: {e}"));
    }

    /// The *sender thread* did not finish inside `shutdown`'s timeout.
    ///
    /// Not the same event as [`Error::FlushTimeout`], which is what you get
    /// back when the buffer itself has not drained in time. That one is
    /// returned to the caller and never arrives here; this one has nobody left
    /// to return to, because the process is on its way out.
    fn flush_timeout(&self, timeout: Duration) {
        self.note(format!(
            "a {}ms flush timed out; unsent events stay buffered",
            timeout.as_millis()
        ));
    }
}
