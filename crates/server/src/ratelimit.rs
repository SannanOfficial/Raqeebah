use std::collections::HashMap;
use std::fmt::Display;
use std::hash::Hash;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Sustained events per second, per service. The CLI batches at 100 events per
/// 100ms, so its steady-state ceiling is about this — high enough that ordinary
/// traffic never meets the limit, low enough that a runaway is bounded.
pub const DEFAULT_EVENTS_PER_SECOND: u32 = 1_000;

/// Enough to absorb a large buffered backlog in one go. A sender that was
/// offline for a while drains what it saved at full speed, then settles.
pub const DEFAULT_BURST_EVENTS: u32 = 20_000;

/// Concurrent ingest requests allowed per service.
///
/// `chain::write_events` opens with `SELECT … FOR UPDATE` on the service row,
/// so requests for one service serialise in Postgres regardless. Past the first
/// couple, extra requests gain no throughput — they park on a row lock *while
/// holding a pool connection*. Enough of them in flight and the whole pool is
/// parked, leaving `/auth/login`, the dashboard and the background timers to
/// starve. Rejecting instead keeps that queue in the sender's own buffer.
///
/// Four is per service, and the pool is `DATABASE_MAX_CONNECTIONS` (twenty by
/// default), so a handful of busy services still leaves room for everything
/// else. Not one, because HMAC verification, JSON decoding and response
/// serialisation overlap usefully, and one cron job legitimately runs on
/// several hosts under a single service.
///
/// The other claim on that pool is password verification, which is why
/// `validate_login_limits` refuses a `--login-max-concurrent` above half of it.
pub const MAX_IN_FLIGHT_PER_SERVICE: usize = 4;

/// Tokens are stored in micro-events.
///
/// With time measured in microseconds, a rate of R events/second is exactly R
/// micro-events per microsecond — so refill is one multiply with no division
/// and nothing to round. Integers rather than floats because a float bucket is
/// not associative: a service charged in a thousand small batches would accrue
/// a subtly different budget from one charged in ten large ones, and no test
/// could pin the difference as an equality.
const SCALE: u64 = 1_000_000;

/// How often the idle sweep may run, whatever the request rate.
const SWEEP_INTERVAL: Duration = Duration::from_secs(60);

/// Why a request was refused.
#[derive(Debug)]
pub enum Refusal {
    /// Out of budget. Carries how long until the request would fit.
    Rate { retry_after: Duration },
    /// Too many requests already in flight for this service.
    InFlight,
}

impl Refusal {
    pub fn retry_after(&self) -> Duration {
        match self {
            Refusal::Rate { retry_after } => *retry_after,
            // A seat frees when an in-flight transaction commits, ordinarily
            // milliseconds away.
            Refusal::InFlight => Duration::from_millis(1),
        }
    }
}

/// Held for the life of an ingest request; releases the seat on drop, so every
/// exit path — success, database error, an early `?` — returns it.
pub struct IngestPermit {
    _seat: OwnedSemaphorePermit,
}

/// A token bucket per key, with an optional concurrency cap per key.
///
/// Generic over the key because two very different things need the same
/// arithmetic: ingest meters a `Uuid` service, and login meters a normalised
/// email. The alternative was a second copy of the bucket, and a bucket whose
/// refill and overflow behaviour is only tested in one of its two copies is
/// worse than a type parameter.
#[derive(Clone)]
pub struct RateLimiter<K> {
    inner: Arc<Inner<K>>,
}

struct Inner<K> {
    /// Events per second. Zero disables the token bucket; the in-flight cap
    /// still applies, because that one protects the connection pool rather
    /// than storage and is not what an operator means by "no rate limit".
    rate: u64,
    shape: Shape,
    state: Mutex<State<K>>,
}

/// Everything about a bucket that does not change once the limiter is built.
///
/// Grouped so the entry and sweep paths take one value instead of three
/// positional numbers that would be easy to transpose.
#[derive(Clone, Copy)]
struct Shape {
    capacity: u64,
    seats_per_key: usize,
    /// A ceiling on tracked keys, or `None` for an unbounded key space.
    ///
    /// Ingest keys are service ids, which only exist because someone registered
    /// them, so the map is bounded by the product. Login keys are whatever an
    /// attacker types into an email field, and an unbounded map there is a
    /// memory leak with a stranger holding the pen.
    max_keys: Option<usize>,
}

struct State<K> {
    keys: HashMap<K, Entry>,
    last_sweep: Instant,
}

struct Entry {
    tokens: u64,
    last_refill: Instant,
    seats: Arc<Semaphore>,
    /// Edge-triggered logging. A line per rejected request would be a log
    /// flood, which is the very thing the limiter exists to prevent.
    throttled: bool,
}

impl<K: Eq + Hash + Clone + Display> RateLimiter<K> {
    pub fn new(events_per_second: u32, burst_events: u32) -> Self {
        Self::with_shape(
            events_per_second,
            burst_events,
            MAX_IN_FLIGHT_PER_SERVICE,
            None,
        )
    }

    /// A limiter for a key space that is not a registered service.
    ///
    /// `seats_per_key` is the concurrency cap each key gets; pass 1 where the
    /// caller enforces its own global cap instead. `max_keys` bounds the map
    /// for key spaces a stranger can enumerate.
    pub fn with_shape(
        events_per_second: u32,
        burst_events: u32,
        seats_per_key: usize,
        max_keys: Option<usize>,
    ) -> Self {
        RateLimiter {
            inner: Arc::new(Inner {
                rate: u64::from(events_per_second),
                shape: Shape {
                    capacity: u64::from(burst_events).saturating_mul(SCALE),
                    seats_per_key: seats_per_key.max(1),
                    max_keys,
                },
                state: Mutex::new(State {
                    keys: HashMap::new(),
                    last_sweep: Instant::now(),
                }),
            }),
        }
    }

    pub fn rate_limiting_disabled(&self) -> bool {
        self.inner.rate == 0
    }

    /// Takes a seat, then charges for the events.
    ///
    /// That order matters. Charging first and then failing to get a seat would
    /// spend budget on work that never happened — the sender retries, is
    /// charged again, and the bucket drains at a multiple of the true event
    /// rate. A wasted `try_acquire_owned` in this order costs nanoseconds.
    pub fn admit(&self, service_id: K, events: usize) -> Result<IngestPermit, Refusal> {
        let seats = {
            let mut state = self.lock();
            let now = Instant::now();
            state.sweep(now, self.inner.shape);
            Arc::clone(&state.entry(service_id.clone(), now, self.inner.shape).seats)
        };

        // Deliberately outside the lock: acquiring must never happen while
        // holding a mutex every other ingest request needs.
        let permit = seats
            .try_acquire_owned()
            .map(|seat| IngestPermit { _seat: seat })
            .map_err(|_| Refusal::InFlight)?;

        self.charge(service_id, events)?;
        Ok(permit)
    }

    /// Charges a key without taking a seat.
    ///
    /// For callers that bound concurrency themselves rather than per key — the
    /// login guard caps Argon2 work globally, because a per-email cap would
    /// still let a thousand distinct emails run a thousand hashes at once.
    pub fn charge_only(&self, key: K, cost: usize) -> Result<(), Refusal> {
        let now = Instant::now();
        {
            let mut state = self.lock();
            state.sweep(now, self.inner.shape);
        }
        self.charge(key, cost)
    }

    /// Charges a service for `events` events.
    ///
    /// The unit is events, not requests, because one request carries up to a
    /// thousand of them — a per-request budget would be wrong by three orders
    /// of magnitude for exactly the client that matters.
    fn charge(&self, service_id: K, events: usize) -> Result<(), Refusal> {
        if self.rate_limiting_disabled() {
            return Ok(());
        }

        let (rate, capacity) = (self.inner.rate, self.inner.shape.capacity);
        let mut state = self.lock();
        let now = Instant::now();
        // Cloned for the map, so the original stays available to name the key
        // in the log lines below. Rendering it up front would allocate a string
        // on every admitted request, and the overwhelming majority never log.
        let entry = state.entry(service_id.clone(), now, self.inner.shape);

        match entry.take(now, events as u64, rate, capacity) {
            Ok(()) => {
                if entry.throttled {
                    entry.throttled = false;
                    tracing::info!(key = %service_id, "caller is within its rate again");
                }
                Ok(())
            }
            Err(refusal) => {
                if !entry.throttled {
                    entry.throttled = true;
                    tracing::warn!(
                        key = %service_id,
                        events,
                        events_per_second = rate,
                        "caller exceeded its rate; requests are being refused"
                    );
                }
                Err(refusal)
            }
        }
    }

    /// Drops state that carries no information. Cheap, synchronous, and safe to
    /// call from a timer.
    pub fn sweep(&self) {
        let capacity = self.inner.shape.capacity;
        let shape = self.inner.shape;
        let mut state = self.lock();
        // Forced, rather than waiting for the interval — the caller is an
        // hourly timer, which is already well past it.
        state.last_sweep = Instant::now() - SWEEP_INTERVAL;
        let _ = capacity;
        state.sweep(Instant::now(), shape);
    }

    /// How many keys are currently tracked. For tests and diagnostics.
    pub fn tracked_keys(&self) -> usize {
        self.lock().keys.len()
    }

    /// A poisoned limiter must not refuse every request for the life of the
    /// process. Nothing inside the critical section can panic, so recovering
    /// the guard is strictly better than propagating.
    fn lock(&self) -> std::sync::MutexGuard<'_, State<K>> {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl<K: Eq + Hash + Clone> State<K> {
    fn entry(&mut self, key: K, now: Instant, shape: Shape) -> &mut Entry {
        if let Some(max) = shape.max_keys
            && !self.keys.contains_key(&key)
            && self.keys.len() >= max
        {
            self.make_room(shape.capacity);
        }

        let seats = shape.seats_per_key;
        let capacity = shape.capacity;
        self.keys.entry(key).or_insert_with(|| Entry {
            // A new service starts full, so a first batch after a long silence
            // is never punished for the silence.
            tokens: capacity,
            last_refill: now,
            seats: Arc::new(Semaphore::new(seats)),
            throttled: false,
        })
    }

    /// Evicts to make space for a key we have never seen.
    ///
    /// Full buckets go first, because a full bucket is indistinguishable from a
    /// fresh one and dropping it grants nothing. Only if there are none does
    /// this drop a drained one, which *is* a free refill for whoever owned it —
    /// unavoidable in a bounded map with an attacker-chosen key space, and the
    /// reason the login guard keeps a global bucket that no amount of key
    /// rotation can escape.
    fn make_room(&mut self, capacity: u64) {
        let full: Option<K> = self
            .keys
            .iter()
            .find(|(_, entry)| entry.tokens >= capacity)
            .map(|(key, _)| key.clone());

        let victim = full.or_else(|| self.keys.keys().next().cloned());
        if let Some(victim) = victim {
            self.keys.remove(&victim);
        }
    }

    /// Forgets services whose state carries no information.
    ///
    /// The condition is *bucket is full*, not *service is idle*. Evicting a
    /// drained bucket would be a free-refill exploit: spend the whole burst, go
    /// quiet long enough to be forgotten, come back to a fresh one. A bucket
    /// refilled to capacity is genuinely indistinguishable from a new one, so
    /// dropping it costs nothing — and that is the only case where that holds.
    ///
    /// An entry with a seat outstanding is kept regardless: its semaphore is
    /// what bounds that request's peers, and replacing it mid-flight would
    /// silently double the cap.
    fn sweep(&mut self, now: Instant, shape: Shape) {
        if now.duration_since(self.last_sweep) < SWEEP_INTERVAL {
            return;
        }
        self.last_sweep = now;
        self.keys.retain(|_, entry| {
            let full = entry.tokens >= shape.capacity;
            let busy = entry.seats.available_permits() < shape.seats_per_key;
            !full || busy || entry.throttled
        });
    }
}

impl Entry {
    /// The token bucket.
    ///
    /// `now` is a parameter rather than read inside, which is what lets the
    /// whole refill and refusal path be tested as a pure function without a
    /// clock abstraction or an async runtime.
    fn take(
        &mut self,
        now: Instant,
        cost_events: u64,
        rate: u64,
        capacity: u64,
    ) -> Result<(), Refusal> {
        self.refill(now, rate, capacity);

        let need = cost_events.saturating_mul(SCALE);
        if self.tokens >= need {
            self.tokens -= need;
            return Ok(());
        }

        // A refused charge debits nothing. Partial debiting would mean a sender
        // stuck above the burst drains the bucket to zero on every rejection,
        // starving every other sender sharing that service.
        let deficit = (need - self.tokens).min(capacity);
        Err(Refusal::Rate {
            retry_after: Duration::from_micros(deficit.div_ceil(rate.max(1))),
        })
    }

    fn refill(&mut self, now: Instant, rate: u64, capacity: u64) {
        if rate == 0 {
            return;
        }

        let elapsed_us = now.saturating_duration_since(self.last_refill).as_micros() as u64;

        // Clamp before multiplying, not after. A process idle for a year would
        // otherwise compute 3.15e13 × rate, which overflows u64 at any large
        // rate — wrapping to a small number in release, i.e. silently *losing*
        // budget, and panicking in debug.
        let full_from_empty_us = capacity / rate;
        if elapsed_us >= full_from_empty_us {
            self.tokens = capacity;
            self.last_refill = now;
            return;
        }

        self.tokens = capacity.min(self.tokens + elapsed_us * rate);

        // Advance by what was actually accounted for, never straight to `now`.
        // `as_micros` truncates, and assigning `now` would discard the
        // sub-microsecond remainder on every call — throttling a busy service
        // below its configured rate with no visible symptom.
        self.last_refill += Duration::from_micros(elapsed_us);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    /// The shape the ingest limiter runs with, for the tests that drive `State`
    /// directly rather than going through `RateLimiter`.
    fn ingest_shape() -> Shape {
        Shape {
            capacity: CAPACITY,
            seats_per_key: MAX_IN_FLIGHT_PER_SERVICE,
            max_keys: None,
        }
    }

    const RATE: u64 = 1_000;
    const BURST: u64 = 20_000;
    const CAPACITY: u64 = BURST * SCALE;

    fn entry(now: Instant) -> Entry {
        Entry {
            tokens: CAPACITY,
            last_refill: now,
            seats: Arc::new(Semaphore::new(MAX_IN_FLIGHT_PER_SERVICE)),
            throttled: false,
        }
    }

    #[test]
    fn a_full_bucket_admits_a_maximal_batch_then_refuses() {
        let t0 = Instant::now();
        let mut e = entry(t0);

        assert!(e.take(t0, BURST, RATE, CAPACITY).is_ok());
        assert!(e.take(t0, 1, RATE, CAPACITY).is_err());
    }

    /// The hint has to be honest: waiting exactly that long must make the retry
    /// fit. A hint that is still short leaves clients retrying into a refusal
    /// forever.
    #[test]
    fn waiting_the_advertised_time_admits_the_retry() {
        let t0 = Instant::now();
        let mut e = entry(t0);
        e.take(t0, BURST, RATE, CAPACITY).unwrap();

        let Err(Refusal::Rate { retry_after }) = e.take(t0, 500, RATE, CAPACITY) else {
            panic!("expected a rate refusal");
        };
        assert!(retry_after > Duration::ZERO);
        assert!(e.take(t0 + retry_after, 500, RATE, CAPACITY).is_ok());
    }

    #[test]
    fn refill_is_exactly_the_configured_rate() {
        let t0 = Instant::now();
        let mut e = entry(t0);
        e.take(t0, BURST, RATE, CAPACITY).unwrap();

        let one_second = t0 + Duration::from_secs(1);
        assert!(e.take(one_second, RATE, RATE, CAPACITY).is_ok());

        let mut e = entry(t0);
        e.take(t0, BURST, RATE, CAPACITY).unwrap();
        assert!(e.take(one_second, RATE + 1, RATE, CAPACITY).is_err());
    }

    /// Pins `last_refill += elapsed` against `= now`.
    ///
    /// `as_micros` truncates, so assigning `now` throws away the remainder on
    /// every call. A service making closely spaced calls would then accrue far
    /// less than its configured rate — throttled, with nothing to show why.
    #[test]
    fn closely_spaced_calls_do_not_lose_budget() {
        let t0 = Instant::now();
        let mut e = entry(t0);
        e.take(t0, BURST, RATE, CAPACITY).unwrap();

        for i in 1..=1000u32 {
            e.refill(t0 + Duration::from_nanos(u64::from(i)), RATE, CAPACITY);
        }

        // A full second has still only bought a second's worth.
        assert!(
            e.take(t0 + Duration::from_secs(1), RATE, RATE, CAPACITY)
                .is_ok()
        );
    }

    #[test]
    fn burst_is_a_ceiling_not_an_accruing_credit() {
        let t0 = Instant::now();
        let mut e = entry(t0);
        e.take(t0, BURST, RATE, CAPACITY).unwrap();

        let hour = t0 + Duration::from_secs(3600);
        assert!(e.take(hour, BURST, RATE, CAPACITY).is_ok());
        assert!(e.take(hour, 1, RATE, CAPACITY).is_err());
    }

    /// Clamp-before-multiply. Without it this overflows u64 and either wraps
    /// (losing budget) or panics in debug.
    #[test]
    fn a_year_of_idleness_cannot_overflow() {
        let t0 = Instant::now();
        let mut e = entry(t0);
        e.take(t0, BURST, RATE, CAPACITY).unwrap();

        let year = t0 + Duration::from_secs(86_400 * 365);
        e.refill(year, 1_000_000, CAPACITY);
        assert_eq!(e.tokens, CAPACITY);
    }

    /// The reason the budget is events and not requests: one batch of a
    /// thousand must cost exactly what a thousand singles cost. Integer tokens
    /// make this an equality rather than an approximation.
    #[test]
    fn cost_is_charged_per_event() {
        let t0 = Instant::now();

        let mut batched = entry(t0);
        batched.take(t0, 1000, RATE, CAPACITY).unwrap();

        let mut singles = entry(t0);
        for _ in 0..1000 {
            singles.take(t0, 1, RATE, CAPACITY).unwrap();
        }

        assert_eq!(batched.tokens, singles.tokens);
    }

    #[test]
    fn a_refused_charge_costs_nothing() {
        let t0 = Instant::now();
        let mut e = entry(t0);
        let before = e.tokens;

        assert!(e.take(t0, BURST + 1, RATE, CAPACITY).is_err());
        assert_eq!(e.tokens, before);
    }

    /// A cost beyond the whole bucket cannot be satisfied by waiting, so the
    /// hint is the full refill time rather than an under-estimate that sends
    /// the caller back for another refusal.
    #[test]
    fn an_impossible_cost_reports_a_bounded_wait() {
        let t0 = Instant::now();
        let mut e = entry(t0);

        let Err(Refusal::Rate { retry_after }) = e.take(t0, BURST * 10, RATE, CAPACITY) else {
            panic!("expected a rate refusal");
        };
        assert_eq!(retry_after, Duration::from_secs(BURST / RATE));
    }

    /// The eviction-safety argument, asserted directly: a bucket refilled to
    /// capacity behaves identically to a fresh one, which is why dropping it
    /// gives nothing away.
    #[test]
    fn a_refilled_bucket_matches_a_fresh_one() {
        let t0 = Instant::now();
        let mut used = entry(t0);
        used.take(t0, BURST, RATE, CAPACITY).unwrap();

        let later = t0 + Duration::from_secs(BURST / RATE);
        used.refill(later, RATE, CAPACITY);

        assert_eq!(used.tokens, entry(later).tokens);
    }

    #[test]
    fn a_zero_rate_disables_the_bucket() {
        let limiter = RateLimiter::new(0, 0);
        assert!(limiter.rate_limiting_disabled());
        assert!(limiter.charge(Uuid::nil(), 10_000_000).is_ok());
    }

    #[test]
    fn buckets_are_per_service() {
        let limiter = RateLimiter::new(1000, 2000);
        let noisy = Uuid::new_v4();

        assert!(limiter.charge(noisy, 2000).is_ok());
        assert!(limiter.charge(noisy, 1000).is_err());
        assert!(limiter.charge(Uuid::new_v4(), 2000).is_ok());
    }

    #[test]
    fn in_flight_seats_are_capped_and_returned_on_drop() {
        let limiter = RateLimiter::new(0, 0);
        let service = Uuid::new_v4();

        let held: Vec<_> = (0..MAX_IN_FLIGHT_PER_SERVICE)
            .map(|_| limiter.admit(service, 1).expect("seat available"))
            .collect();
        assert!(limiter.admit(service, 1).is_err());
        assert!(limiter.admit(Uuid::new_v4(), 1).is_ok());

        drop(held);
        assert!(limiter.admit(service, 1).is_ok());
    }

    /// A refused charge must not keep the seat it took on the way in.
    #[test]
    fn a_rate_refusal_releases_its_seat() {
        let limiter = RateLimiter::new(1000, 1000);
        let service = Uuid::new_v4();

        limiter.admit(service, 1000).unwrap();
        for _ in 0..MAX_IN_FLIGHT_PER_SERVICE * 2 {
            assert!(matches!(
                limiter.admit(service, 1000),
                Err(Refusal::Rate { .. })
            ));
        }
    }

    /// Evicting a drained bucket would be a free refill: spend the burst, go
    /// quiet, come back to a full one.
    #[test]
    fn the_sweep_keeps_a_drained_bucket_and_drops_a_full_one() {
        let t0 = Instant::now();
        let mut state = State {
            keys: HashMap::new(),
            last_sweep: t0,
        };

        let drained = Uuid::new_v4();
        let full = Uuid::new_v4();
        state.entry(drained, t0, ingest_shape()).tokens = 0;
        state.entry(full, t0, ingest_shape());

        state.sweep(t0 + SWEEP_INTERVAL + Duration::from_secs(1), ingest_shape());

        assert!(state.keys.contains_key(&drained));
        assert!(!state.keys.contains_key(&full));
    }

    /// Evicting a service mid-request would hand its next request a fresh
    /// semaphore, silently doubling the cap.
    #[test]
    fn the_sweep_keeps_a_service_with_a_request_in_flight() {
        let t0 = Instant::now();
        let mut state = State {
            keys: HashMap::new(),
            last_sweep: t0,
        };

        let busy = Uuid::new_v4();
        let seats = Arc::clone(&state.entry(busy, t0, ingest_shape()).seats);
        let _held = seats.try_acquire_owned().unwrap();

        state.sweep(t0 + SWEEP_INTERVAL + Duration::from_secs(1), ingest_shape());
        assert!(state.keys.contains_key(&busy));
    }

    /// A realistic flood: 1000-event batches roughly 250ms apart, which is
    /// what a sender draining a backlog actually looks like. Refill and charge
    /// interact here in a way the single-shot tests do not exercise.
    #[test]
    fn a_sustained_flood_is_eventually_refused() {
        let t0 = Instant::now();
        let mut e = entry(t0);

        let mut admitted = 0;
        for i in 0..80u32 {
            let now = t0 + Duration::from_millis(u64::from(i) * 252);
            if e.take(now, 1000, RATE, CAPACITY).is_ok() {
                admitted += 1;
            } else {
                break;
            }
        }

        // Budget is the burst plus what refills during the run, not unbounded.
        assert!(
            admitted < 40,
            "admitted {admitted} batches of 1000 before refusing"
        );
    }

    #[test]
    fn the_sweep_runs_at_most_once_per_interval() {
        let t0 = Instant::now();
        let mut state = State {
            keys: HashMap::new(),
            last_sweep: t0,
        };
        state.entry(Uuid::new_v4(), t0, ingest_shape());

        state.sweep(t0 + Duration::from_secs(1), ingest_shape());
        assert_eq!(state.keys.len(), 1);
    }
}
