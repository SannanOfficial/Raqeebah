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
use tracing_subscriber::filter::{LevelFilter, filter_fn};
use tracing_subscriber::prelude::*;

/// The target prefix this example's own events carry. A real application would
/// list its own crates here.
const APP: &str = "tracing_hook";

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
        .with(tracing_subscriber::fmt::layer().with_filter(LevelFilter::INFO))
        // **Scope the Raqeebah layer to your own crates.** An allowlist, not a
        // denylist, and the difference is not pedantic: an unfiltered layer
        // captures every crate in the process, including the HTTP stack this
        // SDK sends over. Those emit a TRACE line per chunk, each becomes an
        // event to deliver, delivering it emits more TRACE lines, and the loop
        // outruns the sender — this example was written with a denylist first
        // and it timed out its own flush with two hundred events still queued.
        //
        // Excluding `raqeebah` alone would not have saved it either, though
        // that part is also true: `DefaultReporter` reports delivery trouble
        // through `tracing`, so a server that is down produces a warning the
        // layer would dutifully queue for the server that is down.
        .with(
            raqeebah
                .tracing_layer()
                .with_filter(filter_fn(|meta| meta.target().starts_with(APP))),
        )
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
