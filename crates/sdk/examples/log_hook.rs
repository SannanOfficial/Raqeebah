//! Capturing an application on the older `log` facade.
//!
//! ```text
//! cargo run -p raqeebah-sdk --example log_hook --features log
//! ```
//!
//! The same idea as the `tracing` hook, for a crate that predates it. The
//! difference that matters: `log` allows exactly one logger per process, so
//! this one **captures without printing** — see the note at the bottom.

mod common;

use std::sync::Arc;
use std::time::Duration;

use raqeebah_sdk::Raqeebah;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // An `Arc`, because `log::set_boxed_logger` installs for the life of the
    // process and the logger has to keep the connection alive.
    let raqeebah = Arc::new(Raqeebah::connect(common::config()).await?);

    log::set_boxed_logger(Box::new(raqeebah.logger()))?;

    // Filtering is `set_max_level`'s job. The logger's own `enabled` always
    // returns true, so that it never disagrees with what the rest of the
    // process thinks the level is.
    log::set_max_level(log::LevelFilter::Info);

    // `target`, `level`, `module_path`, `file` and `line` are all kept as
    // metadata beside the message.
    log::info!("gathered yesterday's rows");
    log::warn!("the billing API took {}ms", 2_400);
    log::debug!("this one is below the max level and never arrives");

    println!("captured against run {}", raqeebah.run_id());

    // `log::Log::flush` is deliberately a no-op here: it is expected to return
    // promptly and has no way to report a timeout, whereas draining to the
    // server is a bounded wait that can fail. This is where that happens, and
    // where the outcome is something you can see.
    raqeebah.shutdown(Duration::from_secs(5)).await?;

    // Worth saying plainly: nothing above was printed to the terminal. `log`
    // permits one logger, and this one records rather than prints. An
    // application that wants both should either combine the two behind a
    // logger of its own, or move to `tracing`, where layers compose by design.
    println!("note: the log lines above went to Raqeebah, not to stderr");
    Ok(())
}
