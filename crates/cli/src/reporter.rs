//! Where the sender's diagnostics go when the front end is a terminal.
//!
//! These messages used to be `eprintln!` calls inside the sender itself. They
//! moved out when the sender did, because a library cannot assume it owns the
//! process's stderr — but the CLI does own it, and the wording is unchanged.

use raqeebah_core::error::ServerError;
use raqeebah_core::sender::{Reporter, Trouble};
use std::time::Duration;

pub struct Stderr;

impl Reporter for Stderr {
    fn buffer_failed(&self, message: &str) {
        eprintln!("raqeebah: {message}");
    }

    fn discarded(&self, e: &ServerError) {
        eprintln!("raqeebah: the server rejected one event and it was dropped: {e}");
    }

    fn evicted(&self, count: u64) {
        eprintln!(
            "raqeebah: {count} buffered event(s) were too old or too many to keep, \
             and were discarded."
        );
    }

    fn failing(&self, trouble: Trouble, message: &str) {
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

    fn recovered(&self) {
        eprintln!("raqeebah: buffered events are being delivered again.");
    }

    fn fatal(&self, e: &ServerError) {
        eprintln!(
            "raqeebah: the server rejected this service's credentials ({e}).\n\
             \x20 Nothing further will be sent, and the buffered events are kept.\n\
             \x20 Re-register the service in the dashboard and run \
             `raqeebah init service <project> <process> --service-id <SERVICE_ID>`."
        );
    }

    fn flush_timeout(&self, timeout: Duration) {
        eprintln!(
            "raqeebah: {}s flush timeout reached; unsent events stay buffered \
             for the next run.",
            timeout.as_secs()
        );
    }
}
