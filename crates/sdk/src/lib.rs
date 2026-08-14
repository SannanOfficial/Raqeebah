//! Send events to Raqeebah from inside your application.
//!
//! The CLI watches a process from outside and can only report what an exit code
//! told it. An SDK is called from within the work, so it knows what it was
//! measuring and can assert `success` or `failure` outright.
//!
//! ```no_run
//! use raqeebah_sdk::{Buffering, Config, Raqeebah};
//! use std::time::Duration;
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! let raqeebah = Raqeebah::connect(
//!     Config::new("https://logs.internal:3000", service_id, api_key)
//!         .buffer(Buffering::Durable("/var/lib/myapp/raqeebah".into())),
//! )
//! .await?;
//!
//! raqeebah.log("starting the nightly report").await?;
//!
//! raqeebah
//!     .track("nightly-report", async {
//!         generate_report().await
//!     })
//!     .await?;
//!
//! // Required. See below.
//! raqeebah.shutdown(Duration::from_secs(5)).await?;
//! # Ok(())
//! # }
//! # async fn generate_report() -> Result<(), std::io::Error> { Ok(()) }
//! # const service_id: uuid::Uuid = uuid::Uuid::nil();
//! # const api_key: &str = "";
//! ```
//!
//! # Flush before you exit
//!
//! [`Raqeebah::flush`] or [`Raqeebah::shutdown`] must be called before the
//! process ends. `Drop` cannot do it: `flush` is async, and blocking inside
//! `Drop` would deadlock the runtime it is being dropped on. What `Drop` does
//! instead is report that events are being abandoned, so the omission is
//! visible rather than silent.
//!
//! # What the guarantees are
//!
//! `log(…).await` returns once the event is **committed to the buffer**, which
//! is the same promise the CLI makes: an outage or a crash delays delivery
//! rather than losing it. It does *not* mean the server has it — delivery
//! happens on a background thread, and its troubles are reported to a
//! [`Reporter`](raqeebah_core::sender::Reporter) rather than returned to the
//! call that produced the event. A logging call is the wrong place to discover
//! that a monitoring server is down.
//!
//! That guarantee depends on [`Buffering::Durable`]. With
//! [`Buffering::InMemory`] there is no disk, and unsent events die with the
//! process.

mod client;
mod config;
mod error;
mod run;
mod worker;

#[cfg(any(feature = "tracing", feature = "log"))]
mod hooks;

pub use client::Raqeebah;
pub use config::{Buffering, Config, DefaultReporter};
pub use error::{Error, Result};
pub use run::Run;

#[cfg(feature = "log")]
pub use hooks::log::Logger;
#[cfg(feature = "tracing")]
pub use hooks::tracing::Layer;

/// Re-exported so callers can supply their own without depending on
/// `raqeebah-core` directly.
///
/// [`ServerError`] is part of that surface rather than an incidental extra:
/// [`Reporter::discarded`] and [`Reporter::fatal`] both take one, so without it
/// the trait could be named here but not implemented here.
pub use raqeebah_core::ServerError;
pub use raqeebah_core::sender::{Reporter, Trouble};
