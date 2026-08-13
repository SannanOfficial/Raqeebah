use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

pub const HEADER_SERVICE_ID: &str = "x-service-id";
pub const HEADER_TIMESTAMP: &str = "x-timestamp";
pub const HEADER_SIGNATURE: &str = "x-signature";

/// Derives the HMAC key from an API key.
///
/// The key is the hex *string* of the SHA-256 of the API key — the same value
/// the server stores in `services.api_key_hash` — and its ASCII bytes are used
/// directly as HMAC key material. See `crates/server/src/auth.rs`, which does
/// `HmacSha256::new_from_slice(api_key_hash.as_bytes())`.
///
/// Not a hardening step, and it must not be mistaken for one: this value is as
/// usable as the API key itself. It is derived here rather than stored so that
/// what sits in the config file stays recognisable — as a credential to a human
/// reading it, and as a secret to a scanner looking for one.
pub fn hmac_key(api_key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(api_key.as_bytes());
    hex::encode(hasher.finalize())
}

/// Signs a request body for a given wall-clock second.
///
/// The message is the decimal timestamp concatenated directly with the raw body
/// bytes — no separator, no method, no path. Mirrors `verify_signature` in
/// `crates/server/src/auth.rs`; the two must not drift.
///
/// The body passed here must be the exact bytes sent. Re-serializing between
/// signing and sending would produce a valid signature over a different
/// document, and the server would reject every request with `bad_signature`.
pub fn sign(hmac_key: &str, timestamp: i64, body: &[u8]) -> String {
    let mut mac = HmacSha256::new_from_slice(hmac_key.as_bytes())
        .expect("HMAC-SHA256 accepts a key of any length");
    mac.update(timestamp.to_string().as_bytes());
    mac.update(body);
    hex::encode(mac.finalize().into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "rqb_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    /// Frozen known-answer vector, computed independently of this code.
    ///
    /// The point is not that these particular bytes are special — it is that a
    /// future dependency bump, or a well-meaning refactor of the message
    /// construction, changes this value and nothing else would notice until
    /// every request in production started failing with `bad_signature`.
    ///
    /// Reproduce with:
    ///
    /// ```text
    /// hk = sha256(KEY).hexdigest()
    /// hmac_sha256(key=hk.encode(), msg=b'1760000000' + body).hexdigest()
    /// ```
    #[test]
    fn signature_matches_a_frozen_vector() {
        assert_eq!(
            hmac_key(KEY),
            "29fb05e4e08bc745435c7d63c1776c28e931e3e2e62f1dff73cce16b67ed6b86"
        );
        assert_eq!(
            sign(&hmac_key(KEY), 1_760_000_000, br#"{"events":[]}"#),
            "f105f9939e6d550f837a2e3dfd0869b3fd1dbfc55ba9f4dbcee6867254fcf5d9"
        );
    }

    /// The hash is over the API key exactly as pasted, with no trimming,
    /// lowercasing or prefix stripping — the server hashes the same string it
    /// generated.
    #[test]
    fn hmac_key_is_the_hex_sha256_of_the_api_key() {
        // sha256("") — pins the construction itself, independent of any key.
        assert_eq!(
            hmac_key(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(hmac_key(KEY).len(), 64);
        assert_ne!(hmac_key(KEY), KEY);
    }

    /// The timestamp and body concatenate with no separator, which means the
    /// boundary between them is ambiguous by design — and that is the one
    /// property every other test in this file would still pass without.
    ///
    /// It is checked rather than assumed because the server does the same
    /// thing, so a separator added here would be a silent incompatibility, not
    /// a compile error.
    #[test]
    fn the_timestamp_and_body_are_not_separated() {
        let key = hmac_key(KEY);
        assert_eq!(sign(&key, 12, b"3body"), sign(&key, 123, b"body"));
    }

    #[test]
    fn any_change_to_the_timestamp_or_body_changes_the_signature() {
        let key = hmac_key(KEY);
        let base = sign(&key, 1_760_000_000, b"{}");
        assert_ne!(base, sign(&key, 1_760_000_001, b"{}"));
        assert_ne!(base, sign(&key, 1_760_000_000, b"{ }"));
        assert_ne!(base, sign(&hmac_key("rqb_other"), 1_760_000_000, b"{}"));
    }
}
