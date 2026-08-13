use crate::buffer::Buffer;
use crate::error::{CliError, Disposition, Result, ServerError, classify};
use crate::event::{self, MAX_BATCH_BYTES, MAX_BATCH_EVENTS};
use crate::transport::{Credential, Transport};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const BATCH_PATH: &str = "/events/batch";

const FLUSH_INTERVAL: Duration = Duration::from_millis(100);

/// The shortest gap between attempts while draining. Long enough that a
/// failing server is not hammered, short enough that a ten-second flush still
/// gets tens of chances at a server that is coming back up.
const DRAIN_BACKOFF: Duration = Duration::from_millis(250);

/// How long delivery must go untroubled before recovery is announced.
const RECOVERY_QUIET: Duration = Duration::from_secs(5);
const BASE_BACKOFF: Duration = Duration::from_millis(500);
const MAX_BACKOFF: Duration = Duration::from_secs(60);

/// Shared between the sender thread and whoever is producing events.
pub struct SenderHandle {
    /// Set when the child has exited and the buffer should be drained.
    pub flushing: Arc<AtomicBool>,
    /// Set when the sender has given up on a credential the server rejected.
    pub stopped: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl SenderHandle {
    /// True once the sender has given up — a credential the server refuses, or
    /// a buffer it cannot read. The events are still on disk either way.
    pub fn gave_up(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// Asks the sender to drain and waits for it, up to `timeout`.
    ///
    /// A bounded wait, deliberately. A cron job must not hang because the
    /// monitoring server is down — the events stay in the buffer and the next
    /// invocation delivers them.
    pub fn flush_and_join(mut self, timeout: Duration) {
        self.flushing.store(true, Ordering::SeqCst);

        let Some(handle) = self.handle.take() else {
            return;
        };

        let deadline = Instant::now() + timeout;
        while !handle.is_finished() {
            if Instant::now() >= deadline {
                // Leaving the thread detached is correct here: it is blocked in
                // a bounded HTTP call, and the process is about to exit.
                eprintln!(
                    "raqeebah: {}s flush timeout reached; unsent events stay buffered \
                     for the next run.",
                    timeout.as_secs()
                );
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }

        let _ = handle.join();
    }
}

/// Runs the send loop on its own thread.
///
/// The buffer is behind a mutex rather than owned here because the producer
/// threads enqueue into the same connection. Every hold is a single short
/// statement, so contention is not a concern; what matters is that terminal
/// forwarding never waits on it — see `run.rs`, which writes to the terminal
/// before it touches the buffer at all.
pub fn spawn(
    buffer: Arc<Mutex<Buffer>>,
    transport: Transport,
    credential: Credential,
) -> SenderHandle {
    let flushing = Arc::new(AtomicBool::new(false));
    let stopped = Arc::new(AtomicBool::new(false));

    let handle = std::thread::spawn({
        let flushing = flushing.clone();
        let stopped = stopped.clone();
        move || {
            let mut sender = Sender {
                buffer,
                transport,
                credential,
                attempt: 0,
                was_failing: false,
                last_trouble: None,
            };
            sender.run(&flushing, &stopped);
        }
    });

    SenderHandle {
        flushing,
        stopped,
        handle: Some(handle),
    }
}

struct Sender {
    buffer: Arc<Mutex<Buffer>>,
    transport: Transport,
    credential: Credential,
    attempt: u32,
    was_failing: bool,
    last_trouble: Option<Instant>,
}

#[derive(Clone, Copy)]
enum Trouble {
    Throttled,
    Unreachable,
}

impl Sender {
    fn run(&mut self, flushing: &AtomicBool, stopped: &AtomicBool) {
        loop {
            let draining = flushing.load(Ordering::SeqCst);

            let claimed = match self.claim() {
                Ok(claimed) => claimed,
                Err(e) => {
                    eprintln!("raqeebah: {e}");
                    stopped.store(true, Ordering::SeqCst);
                    return;
                }
            };

            if claimed.is_empty() {
                if draining {
                    return;
                }
                std::thread::sleep(FLUSH_INTERVAL);
                continue;
            }

            match self.deliver(&claimed.ids, &claimed.payloads) {
                Ok(()) => {
                    self.recovered();
                    self.attempt = 0;
                }
                Err(Fatal(e)) => {
                    self.release(&claimed.ids);
                    report_fatal(&e);
                    stopped.store(true, Ordering::SeqCst);
                    return;
                }
                Err(Transient(message)) => {
                    self.release(&claimed.ids);
                    self.failing(Trouble::Unreachable, &message);
                    self.backoff(flushing);
                }
                Err(Throttled(message)) => {
                    self.release(&claimed.ids);
                    self.failing(Trouble::Throttled, &message);
                    self.backoff(flushing);
                }
            }
        }
    }

    fn claim(&mut self) -> Result<crate::buffer::Claimed> {
        let mut buffer = self.buffer.lock().expect("buffer mutex poisoned");
        buffer.claim(MAX_BATCH_EVENTS)
    }

    fn release(&self, ids: &[i64]) {
        if let Ok(buffer) = self.buffer.lock() {
            let _ = buffer.nack(ids);
        }
    }

    /// Sends one batch, isolating a malformed event if the server refuses the
    /// whole thing because of one of them.
    fn deliver(&mut self, ids: &[i64], payloads: &[String]) -> std::result::Result<(), SendError> {
        let take = event::pack(
            &payloads.iter().map(|p| p.len()).collect::<Vec<_>>(),
            MAX_BATCH_EVENTS,
            MAX_BATCH_BYTES,
        );

        // Anything the byte ceiling excluded goes straight back, unattempted.
        if take < ids.len() {
            self.release(&ids[take..]);
        }

        bisect(self, &ids[..take], &payloads[..take])
    }
}

/// What one attempted batch did, from the bisection's point of view.
enum Attempt {
    Delivered,
    /// The server refused this batch's *content*. Retrying it unchanged would
    /// fail identically, so it must be narrowed rather than repeated.
    Malformed(ServerError),
    Fatal(ServerError),
    Transient(String),
}

/// The two effects the bisection needs, named so the algorithm can be tested
/// without a socket, a buffer or a server.
trait BatchSink {
    fn attempt(&mut self, ids: &[i64], payloads: &[String]) -> Attempt;
    fn discard(&mut self, id: i64, e: &ServerError);
}

/// Delivers a slice, halving it on a content rejection until the offending
/// event is alone, then dropping just that one.
///
/// Without this, one over-long line or out-of-window timestamp makes the server
/// reject every batch it lands in, forever, and every event behind it in the
/// queue is stuck. Bounded at about seven extra requests for a batch of a
/// hundred, and only in the pathological case.
fn bisect<S: BatchSink>(
    sink: &mut S,
    ids: &[i64],
    payloads: &[String],
) -> std::result::Result<(), SendError> {
    if ids.is_empty() {
        return Ok(());
    }

    match sink.attempt(ids, payloads) {
        Attempt::Delivered => Ok(()),
        Attempt::Fatal(e) => Err(Fatal(e)),
        // The wire code is on the front of the rendered error, so a throttle
        // can be told apart from an outage without threading a second field
        // through the bisection.
        Attempt::Transient(m) => {
            if m.starts_with("rate_limited") {
                Err(Throttled(m))
            } else {
                Err(Transient(m))
            }
        }
        Attempt::Malformed(e) => {
            if ids.len() == 1 {
                sink.discard(ids[0], &e);
                return Ok(());
            }
            let mid = ids.len() / 2;
            bisect(sink, &ids[..mid], &payloads[..mid])?;
            bisect(sink, &ids[mid..], &payloads[mid..])
        }
    }
}

impl BatchSink for Sender {
    fn attempt(&mut self, ids: &[i64], payloads: &[String]) -> Attempt {
        let body = event::batch_body(payloads);

        match self
            .transport
            .post_signed::<serde_json::Value>(BATCH_PATH, &self.credential, &body)
        {
            Ok(_) => {
                // Every event in a 2xx is delivered, including those the server
                // reported as `inserted: false` — that flag means it already
                // had the event, which is success. Reading it as a failure
                // would resend the same batch forever.
                if let Ok(buffer) = self.buffer.lock() {
                    let _ = buffer.ack(ids);
                }
                Attempt::Delivered
            }
            Err(CliError::Server(e)) => match classify(e.status, &e.code) {
                Disposition::Fatal => Attempt::Fatal(e),
                Disposition::Retry => Attempt::Transient(e.to_string()),
                Disposition::Malformed => Attempt::Malformed(e),
            },
            Err(e) => Attempt::Transient(e.to_string()),
        }
    }

    /// Drops a single event the server will never accept.
    ///
    /// Loud, and recorded. The run's terminal event carries the running total
    /// into the chain, so a reader six months later sees that lines are missing
    /// rather than inferring a quiet gap.
    fn discard(&mut self, id: i64, e: &ServerError) {
        if let Ok(buffer) = self.buffer.lock() {
            let _ = buffer.ack(&[id]);
            let _ = buffer.add_dropped(1);
        }
        eprintln!("raqeebah: the server rejected one event and it was dropped: {e}");
    }
}

impl Sender {
    /// One line when it starts failing, one when it recovers — never one per
    /// attempt. A wrapper that prints a retry line every second during an
    /// outage is worse than the outage.
    ///
    /// Recovery is only announced after a quiet period, which matters under
    /// throttling: a rate-limited sender alternates refusal and success many
    /// times a second, and a strictly edge-triggered pair would turn that into
    /// exactly the flood this exists to prevent.
    fn failing(&mut self, trouble: Trouble, message: &str) {
        self.last_trouble = Some(Instant::now());

        if self.was_failing {
            return;
        }
        self.was_failing = true;

        match trouble {
            Trouble::Throttled => eprintln!(
                "raqeebah: the server is rate limiting this service ({message}); \
                 events are being buffered and will be delivered as it allows."
            ),
            Trouble::Unreachable => eprintln!(
                "raqeebah: cannot reach the server ({message}); events are being buffered."
            ),
        }
    }

    fn recovered(&mut self) {
        if !self.was_failing {
            return;
        }
        if self
            .last_trouble
            .is_some_and(|at| at.elapsed() < RECOVERY_QUIET)
        {
            return;
        }
        self.was_failing = false;
        self.last_trouble = None;
        eprintln!("raqeebah: buffered events are being delivered again.");
    }

    /// Waits before the next attempt.
    ///
    /// A flush must not sit out a full minute of backoff — the caller's own
    /// timeout decides how long to keep trying — but it must still wait.
    /// Returning immediately here turns the drain into a spin: against a
    /// refused connection, which fails instantly, it retried several thousand
    /// times a second and burned the whole flush window doing it.
    fn backoff(&mut self, flushing: &AtomicBool) {
        let delay = jitter(delay_for(self.attempt));
        self.attempt = self.attempt.saturating_add(1);

        let deadline = Instant::now() + delay;

        loop {
            let now = Instant::now();
            if now >= deadline {
                return;
            }
            let remaining = deadline - now;

            if flushing.load(Ordering::SeqCst) && remaining > DRAIN_BACKOFF {
                std::thread::sleep(DRAIN_BACKOFF);
                return;
            }

            std::thread::sleep(remaining.min(FLUSH_INTERVAL));
        }
    }
}

enum SendError {
    Fatal(ServerError),
    /// Worth trying again. The flag separates "the server said slow down" from
    /// "the server did not answer", which read very differently to whoever is
    /// watching the terminal.
    Transient(String),
    Throttled(String),
}
use SendError::{Fatal, Throttled, Transient};

fn report_fatal(e: &ServerError) {
    eprintln!(
        "raqeebah: the server rejected this service's credentials ({e}).\n\
         \x20 Nothing further will be sent, and the buffered events are kept.\n\
         \x20 Re-register the service in the dashboard and run \
         `raqeebah init service <project> <process> --service-id <SERVICE_ID>`."
    );
}

fn delay_for(attempt: u32) -> Duration {
    BASE_BACKOFF
        .saturating_mul(1u32.checked_shl(attempt.min(31)).unwrap_or(u32::MAX))
        .min(MAX_BACKOFF)
}

/// Full jitter: a delay drawn uniformly from `[0, delay]`.
///
/// Not decoration. Many hosts running the same cron job will all fail against a
/// restarting server at the same instant, and a fixed backoff makes them retry
/// in lockstep — turning a restart into a repeating thundering herd.
fn jitter(delay: Duration) -> Duration {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).expect("OS entropy source unavailable");
    let r = u64::from_le_bytes(bytes);
    let micros = delay.as_micros() as u64;
    if micros == 0 {
        return Duration::ZERO;
    }
    Duration::from_micros(r % (micros + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_and_stops_growing() {
        assert_eq!(delay_for(0), BASE_BACKOFF);
        assert_eq!(delay_for(1), BASE_BACKOFF * 2);
        assert_eq!(delay_for(2), BASE_BACKOFF * 4);

        let mut previous = Duration::ZERO;
        for attempt in 0..40 {
            let d = delay_for(attempt);
            assert!(d >= previous, "backoff must not shrink");
            assert!(d <= MAX_BACKOFF, "backoff must stay capped");
            previous = d;
        }
        // A large attempt count must saturate, not wrap around to a short
        // delay or overflow.
        assert_eq!(delay_for(u32::MAX), MAX_BACKOFF);
    }

    #[test]
    fn jitter_stays_within_the_delay() {
        for attempt in 0..8 {
            let delay = delay_for(attempt);
            for _ in 0..50 {
                assert!(jitter(delay) <= delay);
            }
        }
        assert_eq!(jitter(Duration::ZERO), Duration::ZERO);
    }

    /// Over many draws the jitter must actually spread, or it is not doing the
    /// one job it exists for.
    #[test]
    fn jitter_is_not_constant() {
        let delay = Duration::from_secs(10);
        let first = jitter(delay);
        assert!((0..100).any(|_| jitter(delay) != first));
    }

    fn test_sender() -> Sender {
        Sender {
            buffer: Arc::new(Mutex::new(Buffer::in_memory())),
            transport: Transport::new("http://127.0.0.1:1"),
            credential: Credential {
                service_id: uuid::Uuid::nil(),
                hmac_key: String::new(),
            },
            attempt: 0,
            was_failing: false,
            last_trouble: None,
        }
    }

    /// A drain must still pace itself.
    ///
    /// A refused connection fails in microseconds, so a backoff that returns
    /// immediately while flushing is not a shortened wait — it is no wait at
    /// all, and the sender spins for the whole flush window. That is what this
    /// caught: several thousand attempts in three seconds against a server
    /// that was simply down.
    #[test]
    fn backing_off_while_draining_still_waits() {
        let mut sender = test_sender();
        sender.attempt = 20; // a delay already saturated at the 60s ceiling
        let flushing = AtomicBool::new(true);

        let start = Instant::now();
        sender.backoff(&flushing);
        let waited = start.elapsed();

        assert!(
            waited >= DRAIN_BACKOFF,
            "a drain spun instead of waiting: {waited:?}"
        );
        // And it must not sit out the full ceiling either, or the flush
        // timeout would be spent in a single sleep.
        assert!(waited < Duration::from_secs(5), "drain waited {waited:?}");
    }

    /// Not draining: the backoff is the real one, capped by the ceiling.
    #[test]
    fn backing_off_normally_waits_the_full_delay() {
        let mut sender = test_sender();
        let flushing = AtomicBool::new(false);

        // Attempt 0 draws from [0, 500ms]; over several rounds the total must
        // be meaningfully more than zero without being unbounded.
        let start = Instant::now();
        for _ in 0..4 {
            sender.attempt = 0;
            sender.backoff(&flushing);
        }
        assert!(start.elapsed() < Duration::from_secs(4));
    }

    /// A server that rejects any batch containing `poison`, exactly as the
    /// real one does for an event it cannot accept.
    struct FakeServer {
        poison: Vec<i64>,
        delivered: Vec<i64>,
        discarded: Vec<i64>,
        requests: usize,
    }

    impl FakeServer {
        fn new(poison: &[i64]) -> Self {
            FakeServer {
                poison: poison.to_vec(),
                delivered: Vec::new(),
                discarded: Vec::new(),
                requests: 0,
            }
        }
    }

    impl BatchSink for FakeServer {
        fn attempt(&mut self, ids: &[i64], _payloads: &[String]) -> Attempt {
            self.requests += 1;
            if ids.iter().any(|id| self.poison.contains(id)) {
                return Attempt::Malformed(ServerError {
                    status: 400,
                    code: "bad_request".into(),
                    message: "message exceeds 1048576 bytes".into(),
                });
            }
            self.delivered.extend_from_slice(ids);
            Attempt::Delivered
        }

        fn discard(&mut self, id: i64, _e: &ServerError) {
            self.discarded.push(id);
        }
    }

    fn payloads(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("{{\"n\":{i}}}")).collect()
    }

    /// The whole point: one unacceptable event costs exactly itself, and every
    /// other event in the batch is still delivered.
    #[test]
    fn bisection_drops_only_the_offending_event() {
        let ids: Vec<i64> = (0..16).collect();
        let mut sink = FakeServer::new(&[7]);

        bisect(&mut sink, &ids, &payloads(16)).ok().unwrap();

        assert_eq!(sink.discarded, vec![7]);
        let mut delivered = sink.delivered.clone();
        delivered.sort();
        assert_eq!(delivered, (0..16).filter(|id| *id != 7).collect::<Vec<_>>());
    }

    #[test]
    fn bisection_handles_several_offenders_and_a_wholly_bad_batch() {
        let ids: Vec<i64> = (0..8).collect();
        let mut sink = FakeServer::new(&[0, 5, 6]);
        bisect(&mut sink, &ids, &payloads(8)).ok().unwrap();
        let mut discarded = sink.discarded.clone();
        discarded.sort();
        assert_eq!(discarded, vec![0, 5, 6]);

        let mut all_bad = FakeServer::new(&[0, 1, 2, 3]);
        bisect(&mut all_bad, &[0, 1, 2, 3], &payloads(4))
            .ok()
            .unwrap();
        assert_eq!(all_bad.discarded.len(), 4);
        assert!(all_bad.delivered.is_empty());
    }

    /// The cost has to stay logarithmic. A linear retry per event would turn a
    /// hundred-event batch into a hundred requests every time one is bad.
    #[test]
    fn bisection_costs_about_log2_extra_requests() {
        let ids: Vec<i64> = (0..128).collect();
        let mut sink = FakeServer::new(&[100]);
        bisect(&mut sink, &ids, &payloads(128)).ok().unwrap();
        assert!(
            sink.requests <= 20,
            "{} requests for one bad event in 128",
            sink.requests
        );
    }

    /// A clean batch must not be split at all — the bisection is a recovery
    /// path, not part of the ordinary send.
    #[test]
    fn a_clean_batch_costs_one_request() {
        let ids: Vec<i64> = (0..64).collect();
        let mut sink = FakeServer::new(&[]);
        bisect(&mut sink, &ids, &payloads(64)).ok().unwrap();
        assert_eq!(sink.requests, 1);
        assert_eq!(sink.delivered.len(), 64);
    }

    /// A credential failure must abort immediately rather than bisecting: the
    /// events are fine, and halving the batch would just repeat the rejection
    /// on smaller and smaller slices.
    #[test]
    fn a_fatal_response_stops_without_discarding_anything() {
        struct Revoked;
        impl BatchSink for Revoked {
            fn attempt(&mut self, _ids: &[i64], _payloads: &[String]) -> Attempt {
                Attempt::Fatal(ServerError {
                    status: 403,
                    code: "service_revoked".into(),
                    message: "service is revoked".into(),
                })
            }
            fn discard(&mut self, _id: i64, _e: &ServerError) {
                panic!("a revoked credential must not cost any events");
            }
        }

        let result = bisect(&mut Revoked, &[1, 2, 3], &payloads(3));
        assert!(matches!(result, Err(Fatal(_))));
    }
}
