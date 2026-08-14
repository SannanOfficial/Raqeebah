//! The half of a Raqeebah sender that has nothing to do with where events come
//! from.
//!
//! A collector — the CLI wrapping a process, the CLI following a file, an SDK
//! called from inside an application — differs from another only in how it
//! learns that something happened. What follows is identical: build an event,
//! persist it before trying to send it, batch what is pending, sign the exact
//! bytes, post them, and clear only what the server confirmed.
//!
//! That second half lives here. Nothing in this crate knows about arguments,
//! configuration files, terminals or exit codes, and nothing in it writes to
//! stdout or stderr — diagnostics go to a [`Reporter`] the caller supplies, so
//! a library embedded in someone else's process never speaks over their output.
//!
//! [`Reporter`]: sender::Reporter

pub mod buffer;
pub mod credentials;
pub mod error;
pub mod event;
pub mod sender;
pub mod signing;
pub mod transport;

pub use error::{CoreError, Disposition, Result, ServerError, classify};
