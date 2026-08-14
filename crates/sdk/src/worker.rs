//! The thread that owns the buffer.
//!
//! `raqeebah-core` is blocking: the buffer is SQLite through `rusqlite`, and the
//! sender is a thread doing synchronous HTTP. Calling either from an async task
//! would block whichever executor thread happened to be running it.
//!
//! So the async surface never touches them. It sends a [`Command`] down a
//! channel to this thread, which does the blocking work and answers on a
//! `oneshot`. That is what lets `log().await` mean *the event is committed*
//! rather than *the event has been handed off* — the reply is only sent after
//! the transaction commits.
//!
//! Commands are processed in order, which is what makes `flush` correct: every
//! event produced before it is already committed by the time the flush begins.

use crate::error::{Error, Result};
use raqeebah_core::buffer::Buffer;
use raqeebah_core::event::Event;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

/// How long the flush loop waits between checks of the pending count.
const FLUSH_POLL: Duration = Duration::from_millis(25);

/// The most events folded into one transaction. High enough that a burst
/// amortises the commit, low enough that the callers at the front of it are not
/// kept waiting on the ones behind.
const MAX_COMMIT_BATCH: usize = 256;

pub(crate) enum Command {
    /// Persist one event and tell the caller when it is safe.
    Record(Box<Event>, oneshot::Sender<Result<()>>),
    /// Wait for the buffer to drain, up to a deadline.
    Flush(Duration, oneshot::Sender<Result<()>>),
}

#[derive(Clone)]
pub(crate) struct Handle {
    tx: mpsc::UnboundedSender<Command>,
}

impl Handle {
    pub(crate) fn record(&self, event: Event) -> oneshot::Receiver<Result<()>> {
        let (ack, rx) = oneshot::channel();
        if self.tx.send(Command::Record(Box::new(event), ack)).is_err() {
            // The worker is gone. Answer through a fresh channel rather than
            // leaving the caller waiting on one nobody holds.
            let (ack, rx) = oneshot::channel();
            let _ = ack.send(Err(Error::Disconnected));
            return rx;
        }
        rx
    }

    /// Records without waiting for the commit.
    ///
    /// For the logging hooks. `log::Log::log` and a `tracing` layer's
    /// `on_event` are synchronous and are called from wherever the logging
    /// statement was — they cannot await, and blocking there would stall the
    /// application to write a log line. The event is still committed; the
    /// caller simply does not learn when.
    #[cfg(any(feature = "tracing", feature = "log"))]
    pub(crate) fn record_detached(&self, event: Event) {
        let (ack, _discard) = oneshot::channel();
        let _ = self.tx.send(Command::Record(Box::new(event), ack));
    }

    pub(crate) fn flush(&self, timeout: Duration) -> oneshot::Receiver<Result<()>> {
        let (ack, rx) = oneshot::channel();
        if self.tx.send(Command::Flush(timeout, ack)).is_err() {
            let (ack, rx) = oneshot::channel();
            let _ = ack.send(Err(Error::Disconnected));
            return rx;
        }
        rx
    }
}

/// Starts the worker on its own thread.
pub(crate) fn spawn(buffer: Arc<Mutex<Buffer>>) -> (Handle, std::thread::JoinHandle<()>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let handle = std::thread::Builder::new()
        .name("raqeebah-ingest".into())
        .spawn(move || run(buffer, rx))
        .expect("could not start the Raqeebah ingest thread");

    (Handle { tx }, handle)
}

fn run(buffer: Arc<Mutex<Buffer>>, mut rx: mpsc::UnboundedReceiver<Command>) {
    // `blocking_recv` is correct here and not a hazard: this is a thread this
    // crate owns and no runtime is driving it.
    while let Some(command) = rx.blocking_recv() {
        match command {
            Command::Record(event, ack) => {
                let mut events = vec![*event];
                let mut acks = vec![ack];

                // Take whatever else is already waiting, so a burst costs one
                // commit rather than one per event.
                while events.len() < MAX_COMMIT_BATCH {
                    match rx.try_recv() {
                        Ok(Command::Record(event, ack)) => {
                            events.push(*event);
                            acks.push(ack);
                        }
                        // A flush arrived mid-batch. Commit what is in hand
                        // first — the flush must not observe a buffer that is
                        // missing events produced before it.
                        Ok(Command::Flush(timeout, flush_ack)) => {
                            commit(&buffer, &events, acks);
                            do_flush(&buffer, timeout, flush_ack);
                            events = Vec::new();
                            acks = Vec::new();
                            break;
                        }
                        Err(_) => break,
                    }
                }

                if !acks.is_empty() {
                    commit(&buffer, &events, acks);
                }
            }
            Command::Flush(timeout, ack) => do_flush(&buffer, timeout, ack),
        }
    }
}

/// One transaction, then one answer per caller.
///
/// The whole batch lands or none of it does, so every caller in it gets the
/// same answer — there is no state where some of them were told their event was
/// safe and the transaction then rolled back underneath them.
fn commit(buffer: &Arc<Mutex<Buffer>>, events: &[Event], acks: Vec<oneshot::Sender<Result<()>>>) {
    let outcome = match buffer.lock() {
        Ok(mut buffer) => buffer.enqueue_all(events).map_err(Error::from),
        Err(_) => Err(Error::Buffer("the event buffer is poisoned".into())),
    };

    for ack in acks {
        let answer = match &outcome {
            Ok(()) => Ok(()),
            Err(e) => Err(Error::Buffer(e.to_string())),
        };
        // A caller that stopped waiting is not a problem — its event is
        // committed either way.
        let _ = ack.send(answer);
    }
}

/// Waits for the sender to clear the buffer.
///
/// Bounded, deliberately, and for the same reason the CLI's flush is: a process
/// must not hang on its way out because the monitoring server is down. What is
/// still buffered stays buffered and goes on the next start.
fn do_flush(buffer: &Arc<Mutex<Buffer>>, timeout: Duration, ack: oneshot::Sender<Result<()>>) {
    let deadline = Instant::now() + timeout;

    let answer = loop {
        let pending = match buffer.lock() {
            Ok(buffer) => buffer.pending(),
            Err(_) => break Err(Error::Buffer("the event buffer is poisoned".into())),
        };

        match pending {
            Ok(0) => break Ok(()),
            Ok(pending) => {
                if Instant::now() >= deadline {
                    break Err(Error::FlushTimeout { pending });
                }
            }
            Err(e) => break Err(Error::from(e)),
        }

        std::thread::sleep(FLUSH_POLL);
    };

    let _ = ack.send(answer);
}
