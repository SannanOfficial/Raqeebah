//! Attach once at startup; everything through the logger after that is
//! captured.
//!
//! Both hooks are synchronous — `log::Log::log` and
//! `tracing_subscriber::Layer::on_event` take `&self` and return `()`, and are
//! called from wherever the logging statement was. They cannot await, and they
//! must not block, so they hand the event to the worker and do not wait for the
//! commit.
//!
//! That is a real difference from [`Raqeebah::log`](crate::Raqeebah::log),
//! which returns only once the event is durably buffered. An event captured by
//! a hook is committed a moment later instead. A `flush` before exit covers the
//! difference; without one, the last few log lines can be lost even with
//! durable buffering.

#[cfg(feature = "log")]
pub mod log;
#[cfg(feature = "tracing")]
pub mod tracing;
