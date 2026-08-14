//! What an unauthenticated caller is allowed to spend on a password guess.
//!
//! Argon2 is deliberately expensive — about 19 MB and tens of milliseconds a
//! go. That cost is the point when it is paid by someone guessing, and a
//! problem when it is paid by this process on their behalf: a few hundred
//! concurrent attempts pin the CPU, park connections from a pool of twenty, and
//! the server stops recording anything. A monitoring system that can be
//! silenced by an unauthenticated stranger is not much of one.
//!
//! Three bounds, because each catches what the others miss:
//!
//! - **Seats** cap how much verification runs at once. This is the one that
//!   keeps the server alive, and it holds no matter how the attempts are spread
//!   — across accounts, across connections, all at the same instant.
//! - **A per-email bucket** stops someone grinding one account, which seats
//!   alone would happily let them do slowly and forever.
//! - **A global bucket** catches the attacker who rotates through thousands of
//!   distinct addresses, which the per-email bucket cannot see by construction.
//!
//! Nothing here is keyed on IP. The dashboard signs in through a Next.js server
//! action, so every browser login reaches this process from the dashboard
//! host's address; a per-IP bucket would put every real user in one bucket and
//! hand an attacker the ability to lock everyone out. The normalised email is
//! both available and honest.

use crate::ratelimit::{RateLimiter, Refusal};
use std::sync::Arc;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// Attempts a minute per email before the bucket bites.
pub const DEFAULT_ATTEMPTS_PER_MINUTE: u32 = 10;

/// Attempts a second across every account combined.
///
/// Far above any human rate — a busy morning at a large company is a handful a
/// second — and far below what makes password grinding worthwhile.
pub const DEFAULT_GLOBAL_ATTEMPTS_PER_SECOND: u32 = 20;

/// Password verifications running at once.
///
/// Kept well under the connection pool so that a login burst can never park
/// enough connections to starve ingest, and small enough that Argon2's memory
/// cost stays bounded: this many times ~19 MB is the worst case.
pub const DEFAULT_MAX_CONCURRENT: u32 = 4;

/// How many distinct emails the per-email limiter will track.
///
/// The key space is whatever a stranger types, so it needs a ceiling. Eviction
/// under pressure can hand back a fresh bucket, which is exactly why the global
/// bucket exists — that one has a single key and cannot be rotated away from.
const MAX_TRACKED_EMAILS: usize = 8_192;

const SECONDS_PER_MINUTE: u32 = 60;

/// What one attempt costs against a bucket refilling at one token a second.
///
/// Ten attempts a minute is six seconds an attempt, so an attempt costs six.
/// Anything faster than one a second saturates at a price of one, which is the
/// most the bucket can express — a limit that permissive is not doing much
/// anyway, and `validate_login_limits` refuses the degenerate settings.
fn price_of(attempts_per_minute: u32) -> usize {
    SECONDS_PER_MINUTE
        .div_ceil(attempts_per_minute.max(1))
        .max(1) as usize
}

/// Held for the duration of a password check; the seat returns on drop, so it
/// is released on every path including an early `?` or a panic in the hasher.
pub struct LoginPermit {
    _seat: OwnedSemaphorePermit,
}

#[derive(Clone)]
pub struct LoginGuard {
    per_email: RateLimiter<String>,
    global: RateLimiter<&'static str>,
    seats: Arc<Semaphore>,
    /// Tokens one attempt costs against the per-email bucket. See `new`.
    price: usize,
    enabled: bool,
}

/// The single key of the global bucket. A constant rather than a real value
/// because the whole point is that it cannot be rotated away from.
const ALL_LOGINS: &str = "all-logins";

impl LoginGuard {
    /// `attempts_per_minute` of zero disables the guard entirely, matching how
    /// `INGEST_EVENTS_PER_SECOND=0` disables ingest metering. Tests rely on
    /// this; production should not.
    pub fn new(
        attempts_per_minute: u32,
        global_attempts_per_second: u32,
        max_concurrent: u32,
    ) -> Self {
        LoginGuard {
            // The bucket refills in whole events per second and treats zero as
            // "disabled", so a rate below one a second cannot be expressed as a
            // rate. It is expressed as a price instead: refill one token a
            // second and charge each attempt `60 / attempts_per_minute`, which
            // is the same bucket arithmetic the ingest path is tested on rather
            // than a second implementation of it.
            per_email: RateLimiter::with_shape(1, SECONDS_PER_MINUTE, 1, Some(MAX_TRACKED_EMAILS)),
            global: RateLimiter::with_shape(
                global_attempts_per_second,
                global_attempts_per_second.saturating_mul(10).max(1),
                1,
                Some(1),
            ),
            seats: Arc::new(Semaphore::new(max_concurrent.max(1) as usize)),
            price: price_of(attempts_per_minute),
            enabled: attempts_per_minute > 0 && global_attempts_per_second > 0,
        }
    }

    /// Charges an attempt and takes a seat, or explains the refusal.
    ///
    /// Called before the database is touched, before Argon2 runs and before any
    /// audit entry is written — so a refused attempt costs a hash lookup and
    /// nothing else. That ordering is what keeps failed-login spam from
    /// serialising every audit write in the instance behind its own table lock.
    pub fn admit(&self, email: &str) -> Result<LoginPermit, Refusal> {
        if !self.enabled {
            return Ok(LoginPermit {
                _seat: Arc::clone(&self.seats)
                    .try_acquire_owned()
                    .map_err(|_| Refusal::InFlight)?,
            });
        }

        // Global first. It is the bound that an attacker rotating emails cannot
        // escape, so it should be the one that answers them.
        self.global.charge_only(ALL_LOGINS, 1)?;
        self.per_email.charge_only(email.to_string(), self.price)?;

        let seat = Arc::clone(&self.seats)
            .try_acquire_owned()
            .map_err(|_| Refusal::InFlight)?;

        Ok(LoginPermit { _seat: seat })
    }

    /// Drops per-email state that carries no information. Rides the same hourly
    /// timer as the ingest sweep.
    pub fn sweep(&self) {
        self.per_email.sweep();
        self.global.sweep();
    }

    /// Tracked emails, for tests and diagnostics.
    pub fn tracked_emails(&self) -> usize {
        self.per_email.tracked_keys()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bound that keeps the server alive. Whatever the buckets allow, only
    /// this many password checks may be in flight, because that is what caps
    /// both the CPU burned and the connections parked.
    #[test]
    fn seats_cap_concurrent_verification_and_return_on_drop() {
        let guard = LoginGuard::new(1_000, 1_000, 2);

        let first = guard.admit("a@example.com").unwrap();
        let second = guard.admit("b@example.com").unwrap();
        assert!(guard.admit("c@example.com").is_err());

        drop(first);
        drop(second);
        assert!(guard.admit("d@example.com").is_ok());
    }

    /// Grinding one account runs out of budget while other accounts are
    /// untouched — the property that makes this a credential-stuffing defence
    /// rather than a blunt outage.
    #[test]
    fn one_email_runs_out_without_affecting_another() {
        let guard = LoginGuard::new(6, 1_000, 64);

        let mut refused = false;
        for _ in 0..20 {
            if guard.admit("victim@example.com").is_err() {
                refused = true;
                break;
            }
        }
        assert!(refused, "grinding one account must eventually be refused");

        assert!(
            guard.admit("bystander@example.com").is_ok(),
            "a different account must be unaffected"
        );
    }

    /// The case a per-email bucket cannot see: a different address every time.
    #[test]
    fn rotating_emails_is_still_caught_by_the_global_bucket() {
        let guard = LoginGuard::new(1_000, 1, 512);

        let mut refused = false;
        for i in 0..200 {
            if guard.admit(&format!("nobody{i}@example.com")).is_err() {
                refused = true;
                break;
            }
        }
        assert!(
            refused,
            "email rotation must be bounded by the global bucket"
        );
    }

    /// The key space is attacker-chosen, so the map must not grow with it.
    #[test]
    fn the_tracked_email_map_stays_bounded() {
        let guard = LoginGuard::new(1_000, 1_000_000, 512);

        for i in 0..(MAX_TRACKED_EMAILS + 500) {
            let _ = guard.admit(&format!("nobody{i}@example.com"));
        }

        assert!(
            guard.tracked_emails() <= MAX_TRACKED_EMAILS,
            "tracked {} emails, cap is {MAX_TRACKED_EMAILS}",
            guard.tracked_emails()
        );
    }

    /// Zero disables the buckets the way `INGEST_EVENTS_PER_SECOND=0` does, so
    /// the existing test suite is not silently rewritten by this change. The
    /// seat cap still applies — it protects the process, not a policy.
    #[test]
    fn zero_disables_the_buckets_but_not_the_seats() {
        let guard = LoginGuard::new(0, 0, 2);

        for _ in 0..100 {
            drop(guard.admit("anyone@example.com").unwrap());
        }

        let _held = guard.admit("anyone@example.com").unwrap();
        let _also = guard.admit("anyone@example.com").unwrap();
        assert!(guard.admit("anyone@example.com").is_err());
    }
}
