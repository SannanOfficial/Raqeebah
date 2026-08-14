use crate::Raqeebah;
use log::{Metadata, Record};
use raqeebah_core::event::LOG;
use serde_json::{Map, Value};
use std::sync::Arc;

/// A `log::Log` implementation that sends every record to Raqeebah.
///
/// ```no_run
/// # use std::sync::Arc;
/// # fn example(raqeebah: Arc<raqeebah_sdk::Raqeebah>) {
/// log::set_boxed_logger(Box::new(raqeebah.logger())).unwrap();
/// log::set_max_level(log::LevelFilter::Info);
/// # }
/// ```
///
/// This captures records; it does not print them. An application that also
/// wants its logs on stderr should keep its existing logger and combine the
/// two, or use the `tracing` layer, which composes by design.
///
/// Records attach to the ambient run — the one created at
/// [`connect`](Raqeebah::connect) — because a logger is installed once for the
/// process and has no run of its own.
pub struct Logger {
    raqeebah: Arc<Raqeebah>,
}

impl Logger {
    pub fn new(raqeebah: Arc<Raqeebah>) -> Self {
        Logger { raqeebah }
    }
}

impl log::Log for Logger {
    fn enabled(&self, _metadata: &Metadata) -> bool {
        // Filtering is `log::set_max_level`'s job, and second-guessing it here
        // would mean this logger disagreed with every other one installed.
        true
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }

        let mut fields = Map::new();
        fields.insert("target".into(), Value::from(record.target()));
        fields.insert("level".into(), Value::from(record.level().as_str()));
        if let Some(path) = record.module_path() {
            fields.insert("module_path".into(), Value::from(path));
        }
        if let Some(file) = record.file() {
            fields.insert("file".into(), Value::from(file));
        }
        if let Some(line) = record.line() {
            fields.insert("line".into(), Value::from(line));
        }

        let event =
            self.raqeebah
                .ambient()
                .message(LOG, record.args().to_string(), Value::Object(fields));

        self.raqeebah.worker().record_detached(event);
    }

    /// Deliberately not a flush of the buffer.
    ///
    /// `log::Log::flush` is expected to return promptly and has no way to
    /// report a timeout, whereas draining to the server is a bounded wait that
    /// can fail. Use [`Raqeebah::flush`] for that, where the outcome is
    /// something the caller can see.
    fn flush(&self) {}
}
