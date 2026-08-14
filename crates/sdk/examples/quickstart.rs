//! The smallest complete program: connect, record a few lines, shut down.
//!
//! ```text
//! export RAQEEBAH_SERVER=https://logs.internal:3000
//! export RAQEEBAH_SERVICE_ID=…
//! export RAQEEBAH_API_KEY=rqb_…
//!
//! cargo run -p raqeebah-sdk --example quickstart
//! ```
//!
//! This sends real events to a real server. After it runs, the dashboard shows
//! one run — the *ambient* run, opened by `connect` and left open — with an
//! `init` event and the three lines below.

mod common;

use std::time::Duration;

use raqeebah_sdk::Raqeebah;
use serde_json::json;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // `connect` is not just construction. It checks the key's shape locally,
    // then makes a real `POST /services/whoami` call, so a wrong key fails here
    // — in front of you — instead of surfacing later as a signature rejection
    // on a background thread the application never sees.
    let raqeebah = Raqeebah::connect(common::config()).await?;

    println!("connected; the ambient run is {}", raqeebah.run_id());

    // Returns once the event is committed to the buffer, *not* once the server
    // has it. Delivery happens on a background thread and its troubles go to a
    // Reporter — see the `delivery_health` example. A logging call is the wrong
    // place to discover that a monitoring server is down.
    raqeebah.log("quickstart started").await?;

    raqeebah
        .log_with(
            "reticulating splines",
            json!({ "splines": 42, "phase": "warmup" }),
        )
        .await?;

    raqeebah.log("quickstart finished").await?;

    // Not optional. `Drop` cannot flush — there is no async in `Drop` — so
    // without this the last events wait for the next start instead of going out
    // now. The timeout is what stops a process hanging on its way out because
    // the monitoring server is down.
    raqeebah.shutdown(Duration::from_secs(5)).await?;

    println!("everything recorded has reached the server");
    Ok(())
}
