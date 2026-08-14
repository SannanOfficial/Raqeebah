use chrono::{DateTime, Utc};
use raqeebah_core::signing;
use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

pub use raqeebah_core::credentials::validate_key_shape;

/// What the CLI needs to send as one service.
///
/// The service id is not secret — it travels in cleartext in every request
/// header, and the dashboard shows it in a table. The API key is, which is why
/// `Debug` is written by hand below.
///
/// This stays CLI-side rather than moving to `raqeebah-core` because
/// `registered_at` is a record of a `raqeebah init` that happened, and it is
/// serialized into the config file. An SDK is handed its credentials by the
/// application and has no config file to remember anything in.
#[derive(Clone, Serialize, Deserialize)]
pub struct ServiceCredentials {
    pub service_id: Uuid,
    pub api_key: String,
    pub registered_at: DateTime<Utc>,
}

impl ServiceCredentials {
    pub fn hmac_key(&self) -> String {
        signing::hmac_key(&self.api_key)
    }
}

/// Redacted, deliberately.
///
/// A derived `Debug` puts the API key into any `{:?}`, and the places that
/// happens are exactly the places nobody is thinking about the key: a panic
/// message, a `dbg!` left in during debugging, a future tracing call. The
/// service id stays visible because it identifies the record without exposing
/// anything.
impl fmt::Debug for ServiceCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServiceCredentials")
            .field("service_id", &self.service_id)
            .field("api_key", &"<redacted>")
            .field("registered_at", &self.registered_at)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "rqb_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn debug_never_prints_the_key() {
        let c = ServiceCredentials {
            service_id: Uuid::nil(),
            api_key: GOOD.into(),
            registered_at: Utc::now(),
        };
        let rendered = format!("{c:?}");
        assert!(!rendered.contains(GOOD));
        assert!(rendered.contains("<redacted>"));
    }
}
