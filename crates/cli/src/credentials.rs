use crate::error::{CliError, Result};
use crate::signing;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

const KEY_PREFIX: &str = "rqb_";
const KEY_HEX_LEN: usize = 64;

/// What the CLI needs to send as one service.
///
/// The service id is not secret — it travels in cleartext in every request
/// header, and the dashboard shows it in a table. The API key is, which is why
/// `Debug` is written by hand below.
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

/// Checks an API key's shape before any network call.
///
/// A mistyped or half-pasted key is the common case at setup time, and catching
/// it here costs nothing and explains itself. The format is fixed by
/// `keys::generate_api_key` in `crates/server/src/keys.rs`: the `rqb_` prefix
/// plus 32 bytes of entropy, hex-encoded lowercase.
pub fn validate_key_shape(key: &str) -> Result<()> {
    if key != key.trim() {
        return Err(CliError::Config(
            "the API key has leading or trailing whitespace. \
             Copy it again without the surrounding space."
                .into(),
        ));
    }

    let Some(hex) = key.strip_prefix(KEY_PREFIX) else {
        return Err(CliError::Config(format!(
            "that does not look like a Raqeebah API key — it should start with '{KEY_PREFIX}'."
        )));
    };

    if hex.len() != KEY_HEX_LEN {
        return Err(CliError::Config(format!(
            "the API key should be '{KEY_PREFIX}' followed by {KEY_HEX_LEN} hex characters, \
             but this one has {}. It may have been truncated when copied.",
            hex.len()
        )));
    }

    if !hex
        .bytes()
        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(CliError::Config(
            "the API key contains characters that are not lowercase hex.".into(),
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "rqb_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn a_well_formed_key_passes() {
        assert!(validate_key_shape(GOOD).is_ok());
    }

    #[test]
    fn the_common_paste_mistakes_are_caught() {
        // Whitespace from a double-click selection.
        assert!(validate_key_shape(&format!(" {GOOD}")).is_err());
        assert!(validate_key_shape(&format!("{GOOD}\n")).is_err());
        // A truncated copy.
        assert!(validate_key_shape(&GOOD[..40]).is_err());
        // Someone pasted the service id instead.
        assert!(validate_key_shape("6f1c0b3e-9a2d-4f18-bd77-2c4e1a5b9f30").is_err());
        // Uppercase hex is not what the server generates, so it is not the key.
        assert!(validate_key_shape(&GOOD.to_uppercase()).is_err());
    }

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
