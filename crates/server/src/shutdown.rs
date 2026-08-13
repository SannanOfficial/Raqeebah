use std::time::Duration;
use tokio::sync::watch;

/// A handle every task can watch, cloned into `ServerState`.
///
/// An out-of-band signal is necessary rather than merely convenient. SSE bodies
/// keep `axum::serve` running; `serve` owns the `Router`; the `Router` owns
/// `ServerState`; `ServerState` owns the last `LiveHandle`. So the broadcast
/// sender cannot be dropped to close those streams *before* `serve` returns —
/// the ownership runs in exactly the wrong direction, and waiting on it would
/// deadlock until something killed the process.
#[derive(Clone)]
pub struct Shutdown {
    rx: watch::Receiver<bool>,
}

/// Kept in `main` and never placed in `ServerState`, so the only way to trigger
/// a shutdown is from the signal handler that owns this.
pub struct Controller {
    tx: watch::Sender<bool>,
}

pub fn channel() -> (Controller, Shutdown) {
    let (tx, rx) = watch::channel(false);
    (Controller { tx }, Shutdown { rx })
}

impl Controller {
    pub fn trigger(&self) {
        let _ = self.tx.send(true);
    }
}

impl Shutdown {
    /// A non-blocking check, for a loop that is draining work and wants to stop
    /// between batches rather than park on `wait`.
    pub fn is_shutting_down(&self) -> bool {
        *self.rx.borrow()
    }

    /// Resolves once shutdown has been requested, and immediately thereafter.
    pub async fn wait(&self) {
        let mut rx = self.rx.clone();
        while !*rx.borrow_and_update() {
            // A dropped controller must not wedge every stream open forever;
            // treat the sender going away as a shutdown.
            if rx.changed().await.is_err() {
                return;
            }
        }
    }
}

/// Resolves on the first SIGINT or SIGTERM.
pub async fn signalled() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};

        let mut term = match signal(SignalKind::terminate()) {
            Ok(term) => term,
            Err(e) => {
                tracing::error!(error = %e, "could not listen for SIGTERM");
                let _ = tokio::signal::ctrl_c().await;
                return;
            }
        };

        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }

    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

/// Exits the process if a second signal arrives, or if the drain overruns.
///
/// Both are escape hatches for an operator who has waited long enough, and the
/// second matches the convention the CLI already sets in `signals.rs`.
///
/// Forcing an exit can abort an ingest transaction mid-flight. That is safe and
/// worth stating, because "forced exit" next to "hash chain" reads alarming:
/// Postgres rolls the transaction back, and the sender's idempotency keys make
/// the resend a no-op, so the chain is never left half-written.
pub fn arm_watchdog(timeout: Duration) {
    tokio::spawn(async move {
        signalled().await;
        tracing::warn!("second signal received; exiting now");
        std::process::exit(130);
    });

    tokio::spawn(async move {
        tokio::time::sleep(timeout).await;
        tracing::error!(
            timeout_secs = timeout.as_secs(),
            "shutdown did not finish in time; exiting"
        );
        std::process::exit(1);
    });
}
