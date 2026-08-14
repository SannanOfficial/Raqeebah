//! Capturing an application's existing `tracing` output.
//!
//! ```text
//! cargo run -p raqeebah-sdk --example tracing_hook --features tracing
//! ```
//!
//! Attached once at startup, after which every `tracing` event in the process
//! is recorded as well as printed. There is nothing else to change: no call
//! sites, no wrappers.

mod common;

use std::sync::Arc;
use std::time::Duration;

use raqeebah_sdk::Raqeebah;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::prelude::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // An `Arc`, because a globally installed subscriber outlives every scope
    // and must keep the connection alive — which is also why `shutdown` takes
    // `&self` rather than consuming: with a hook installed there is no moment
    // at which you own the only handle.
    let raqeebah = Arc::new(Raqeebah::connect(common::config()).await?);

    tracing_subscriber::registry()
        // The application's own output, untouched. The Raqeebah layer composes
        // beside it rather than replacing it.
        .with(tracing_subscriber::fmt::layer())
        .with(raqeebah.tracing_layer().with_filter(filter_fn(|meta| {
            // Without this, the SDK's own diagnostics become events to deliver.
            // `DefaultReporter` reports delivery trouble through `tracing`, so
            // a server that is down produces a warning, which the layer would
            // dutifully queue for the server that is down. It is bounded —
            // `failing` fires once per episode, not per attempt — but the
            // record is noise either way.
            !meta.target().starts_with("raqeebah")
        })))
        .init();

    // Fields become the event's metadata; `message` becomes its message. An
    // event with no message at all is stored as its rendered fields rather than
    // as an empty line.
    tracing::info!(
        rows = 18_204,
        source = "ledger",
        "gathered yesterday's rows"
    );
    tracing::warn!(retries = 3, "the billing API is slow");
    tracing::info!(monotonic_counter.batches = 1);

    // Everything lands on the *ambient* run — the one `connect` opened — because
    // a subscriber is installed once for the process and has no run of its own.
    println!("captured against run {}", raqeebah.run_id());

    // Hooks record without waiting: `tracing::info!` is synchronous and cannot
    // await a commit, so the layer hands the event to the worker and returns.
    // That makes a flush before exit matter more here than anywhere else — an
    // event logged a microsecond ago may not be in the buffer yet.
    raqeebah.shutdown(Duration::from_secs(5)).await?;
    Ok(())
}
