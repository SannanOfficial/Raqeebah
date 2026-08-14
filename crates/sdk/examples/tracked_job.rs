//! Runs: the thing the CLI cannot do.
//!
//! ```text
//! cargo run -p raqeebah-sdk --example tracked_job
//! ```
//!
//! A wrapper watching from outside only ever learns an exit code, which is why
//! `raqeebah run` reports `finished` and puts the code in metadata. Called from
//! inside the work, the SDK knows what it was measuring, so it asserts
//! `success` or `failure` outright.
//!
//! Five shapes, in order: a run that succeeds, a run that fails with a reason,
//! `track` over work that returns `Ok`, `track` over work that returns `Err`,
//! and `track` over work that panics. Then one run deliberately left open.

mod common;

use std::fmt;
use std::time::Duration;

use futures_util::FutureExt;
use raqeebah_sdk::Raqeebah;
use serde_json::json;
use std::panic::AssertUnwindSafe;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let raqeebah = Raqeebah::connect(common::config()).await?;

    explicit_success(&raqeebah).await?;
    explicit_failure(&raqeebah).await?;
    tracked_success(&raqeebah).await;
    tracked_failure(&raqeebah).await;
    tracked_panic(&raqeebah).await;
    left_open(&raqeebah).await?;

    raqeebah.shutdown(Duration::from_secs(5)).await?;
    Ok(())
}

/// The long form: start a run, say things about it, end it yourself.
async fn explicit_success(raqeebah: &Raqeebah) -> Result<(), Box<dyn std::error::Error>> {
    // The name is carried in the init event's metadata. There is no run-name
    // column — a run is identified by its id — but metadata is searchable, so
    // that is where a readable label belongs.
    let run = raqeebah.run("nightly-report").await?;
    println!("run {} — nightly-report", run.id());

    run.log("gathering yesterday's rows").await?;
    run.log_with("rows gathered", json!({ "rows": 18_204 }))
        .await?;

    // `success`, `failure` and `failure_with` consume the run, so there is no
    // way to end one twice.
    run.success().await?;
    Ok(())
}

/// A failure carries a reason, and the reason is searchable.
async fn explicit_failure(raqeebah: &Raqeebah) -> Result<(), Box<dyn std::error::Error>> {
    let run = raqeebah.run("upload-invoices").await?;
    println!("run {} — upload-invoices", run.id());

    run.log("connecting to the billing API").await?;

    // The reason goes in the event's `message`, not its metadata, so someone
    // searching for the failure finds it with an ordinary message search.
    run.failure_with(
        "billing API refused the batch",
        json!({ "status": 502, "batch": "2026-08-14" }),
    )
    .await?;
    Ok(())
}

/// The short form. `track` opens the run, awaits the work, and ends the run
/// according to what the work returned.
async fn tracked_success(raqeebah: &Raqeebah) {
    let rows = raqeebah
        .track("rebuild-index", async { rebuild_index(true).await })
        .await;

    // The future's own `Result` comes back untouched — same type, same value.
    // Raqeebah is watching the work, not taking part in it.
    println!("rebuild-index returned {rows:?}");
}

/// A failing future is recorded as a failure and its error is still yours.
async fn tracked_failure(raqeebah: &Raqeebah) {
    let outcome = raqeebah
        .track("rebuild-index", async { rebuild_index(false).await })
        .await;

    match outcome {
        Ok(rows) => println!("unexpectedly rebuilt {rows} rows"),
        // `IndexFailed`, not some wrapper Raqeebah invented. A recording
        // problem never becomes the caller's problem, and the error type stays
        // the caller's own; recording trouble goes to the Reporter instead.
        Err(e) => println!("rebuild-index failed as expected: {e}"),
    }
}

/// A panic is recorded as a failure carrying `{"panicked": true}`, then
/// re-raised unchanged, so the application behaves exactly as it would have.
async fn tracked_panic(raqeebah: &Raqeebah) {
    println!("about to panic on purpose — the backtrace below is expected");

    // `track` re-raises after recording, so this example catches the unwind
    // itself; otherwise it would never reach `shutdown`. An application would
    // normally let the panic travel.
    //
    // This relies on unwinding. Under `panic = "abort"` the process is gone
    // before anything can be recorded — which is why the workspace's
    // `release-cli` profile deliberately leaves `panic` as "unwind".
    let outcome =
        AssertUnwindSafe(raqeebah.track("import-ledger", async { import_ledger().await }))
            .catch_unwind()
            .await;

    match outcome {
        Ok(_) => println!("import-ledger did not panic, which was not the plan"),
        Err(_) => println!("import-ledger panicked; the run is recorded as a failure"),
    }
}

/// Not every run has an outcome yet, and that is a real state rather than a
/// missing one.
async fn left_open(raqeebah: &Raqeebah) -> Result<(), Box<dyn std::error::Error>> {
    {
        let run = raqeebah.run("long-migration").await?;
        println!("run {} — long-migration, left open", run.id());
        run.log("started; this one outlives the process").await?;
    }

    // Dropped without a terminal event. The server's rollup reports it as
    // `open` rather than guessing an outcome — the same reading the ambient run
    // gets, since a process that is still running has neither succeeded nor
    // failed.
    Ok(())
}

async fn rebuild_index(succeed: bool) -> Result<u32, IndexFailed> {
    if succeed {
        Ok(9_812)
    } else {
        Err(IndexFailed("the shard was locked by another writer"))
    }
}

async fn import_ledger() -> Result<(), IndexFailed> {
    // An empty file where a header row was expected. Panics, which is the
    // point.
    let rows: Vec<&str> = "".lines().collect();
    println!("ledger header: {}", rows[0]);
    Ok(())
}

/// An ordinary application error type. `track` asks only for `Display`, which
/// is what it writes into the failure event's message.
#[derive(Debug)]
struct IndexFailed(&'static str);

impl fmt::Display for IndexFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}
