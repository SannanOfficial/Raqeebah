use crate::Raqeebah;
use ::tracing::field::{Field, Visit};
use ::tracing::{Event, Subscriber};
use raqeebah_core::event::LOG;
use serde_json::{Map, Value};
use std::sync::Arc;
use tracing_subscriber::layer::Context;

/// A `tracing` layer that sends every event through it to Raqeebah.
///
/// ```no_run
/// # use std::sync::Arc;
/// # use tracing_subscriber::prelude::*;
/// # fn example(raqeebah: Arc<raqeebah_sdk::Raqeebah>) {
/// tracing_subscriber::registry()
///     .with(raqeebah.tracing_layer())
///     .init();
/// # }
/// ```
///
/// Events attach to the ambient run — the one created at
/// [`connect`](Raqeebah::connect) — because a subscriber is installed once for
/// the process and has no run of its own.
pub struct Layer {
    raqeebah: Arc<Raqeebah>,
}

impl Layer {
    pub fn new(raqeebah: Arc<Raqeebah>) -> Self {
        Layer { raqeebah }
    }
}

impl<S: Subscriber> tracing_subscriber::Layer<S> for Layer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let mut visitor = Collect::default();
        event.record(&mut visitor);

        let metadata = event.metadata();
        let mut fields = visitor.fields;
        fields.insert("target".into(), Value::from(metadata.target()));
        fields.insert("level".into(), Value::from(metadata.level().as_str()));

        // `tracing` events need not carry a message at all — an event may be
        // nothing but structured fields. Rendering the fields keeps the record
        // readable rather than storing an empty line.
        let message = visitor
            .message
            .unwrap_or_else(|| format!("{}", Value::Object(fields.clone())));

        let event = self
            .raqeebah
            .ambient()
            .message(LOG, message, Value::Object(fields));

        self.raqeebah.worker().record_detached(event);
    }
}

/// Pulls the `message` field out and keeps the rest as metadata.
#[derive(Default)]
struct Collect {
    message: Option<String>,
    fields: Map<String, Value>,
}

impl Collect {
    fn insert(&mut self, field: &Field, value: Value) {
        if field.name() == "message"
            && let Value::String(s) = &value
        {
            self.message = Some(s.clone());
            return;
        }
        self.fields.insert(field.name().to_string(), value);
    }
}

impl Visit for Collect {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.insert(field, Value::from(format!("{value:?}")));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.insert(field, Value::from(value));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.insert(field, Value::from(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.insert(field, Value::from(value));
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.insert(field, Value::from(value));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.insert(field, Value::from(value));
    }
}
