use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

const KEY_PREFIX: &str = "rqb_";

/// Generates a new API key: a prefix plus 32 bytes of OS entropy, hex-encoded.
/// The prefix makes leaked keys recognisable in logs and secret scanners.
pub fn generate_api_key() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("OS entropy source unavailable");
    format!("{KEY_PREFIX}{}", hex::encode(bytes))
}

/// Hashes an API key for storage. Only the hash is ever persisted, so a
/// database leak does not yield usable credentials.
///
/// Plain SHA-256 rather than Argon2 is correct here: these keys are 256 bits
/// of true entropy, not human-chosen passwords, so there is nothing to brute
/// force and no need for a slow KDF. Password hashing uses Argon2 instead.
pub fn hash_api_key(key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(key.as_bytes());
    hex::encode(hasher.finalize())
}

/// Compares two hashes in constant time, so timing cannot reveal how much of
/// a candidate key was correct.
pub fn hashes_match(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique_and_prefixed() {
        let a = generate_api_key();
        let b = generate_api_key();
        assert_ne!(a, b);
        assert!(a.starts_with(KEY_PREFIX));
    }

    #[test]
    fn hashing_is_deterministic_and_hides_the_key() {
        let key = generate_api_key();
        assert_eq!(hash_api_key(&key), hash_api_key(&key));
        assert_ne!(hash_api_key(&key), key);
    }

    #[test]
    fn hash_comparison_works() {
        let h = hash_api_key("rqb_test");
        assert!(hashes_match(&h, &hash_api_key("rqb_test")));
        assert!(!hashes_match(&h, &hash_api_key("rqb_other")));
    }
}
