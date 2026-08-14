//! Shared setup for the examples.
//!
//! This is not an example target itself. Cargo infers examples from
//! `examples/*.rs` and `examples/*/main.rs`, so a directory without a `main.rs`
//! is never picked up — while `mod common;` from an example still resolves here,
//! because module paths are relative to the file that declares them.
//!
//! Every example compiles its own copy of this module, so a helper that one of
//! them does not call is genuinely dead code in that build. The allow below
//! keeps `-D warnings` pointed at real problems rather than at that.
#![allow(dead_code)]

use raqeebah_sdk::{Buffering, Config};
use uuid::Uuid;

/// The three things the SDK has no default for, read from the environment.
///
/// Deliberately not a config file: an application already has its own way of
/// holding secrets, and these examples should not suggest that Raqeebah wants
/// to own that. Environment variables are the smallest thing that shows the
/// shape without proposing a pattern.
pub fn config() -> Config {
    Config::new(server(), service_id(), api_key())
}

/// The same, with somewhere specific for unsent events to wait.
///
/// `Config::new` already buffers durably, into `.raqeebah` beside the process.
/// This exists so an example can say out loud where that directory is, or ask
/// for [`Buffering::InMemory`] and explain what it costs.
pub fn config_with(buffer: Buffering) -> Config {
    config().buffer(buffer)
}

fn server() -> String {
    required(
        "RAQEEBAH_SERVER",
        "the base URL of your server, e.g. https://logs.internal:3000",
    )
}

fn api_key() -> String {
    required(
        "RAQEEBAH_API_KEY",
        "the rqb_… key shown once when the service was registered",
    )
}

fn service_id() -> Uuid {
    let raw = required(
        "RAQEEBAH_SERVICE_ID",
        "the service id shown beside the key in the dashboard",
    );

    match Uuid::parse_str(raw.trim()) {
        Ok(id) => id,
        Err(e) => {
            eprintln!("RAQEEBAH_SERVICE_ID is not a UUID: {e}");
            std::process::exit(2);
        }
    }
}

/// Exits rather than panicking: a missing variable is the reader's setup, not a
/// bug in the example, and a backtrace would bury the one line that helps.
fn required(name: &str, what: &str) -> String {
    match std::env::var(name) {
        Ok(value) if !value.trim().is_empty() => value,
        _ => {
            eprintln!("set {name} — {what}");
            std::process::exit(2);
        }
    }
}
