use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use hmac::{Hmac, KeyInit, Mac};
use ml_dsa::signature::Keypair;
use ml_dsa::{MlDsa65, Signature as PqSignature, SigningKey as PqSigningKey};
use sha2::{Digest, Sha256};
use std::io::{IsTerminal, Write};
use std::path::Path;

/// Names the algorithm in every stored key id, so a row says which scheme made
/// its signature without anyone having to infer it from the length.
const PQ_ALGORITHM: &str = "ml-dsa-65";

/// Domain separation for the one derivation below. Changing this changes the
/// ML-DSA key, which makes every stored post-quantum signature unverifiable —
/// it is frozen for the same reason the key file is backed up.
const PQ_SEED_LABEL: &[u8] = b"raqeebah/checkpoint-signing/ml-dsa-65/v1";

#[derive(Debug)]
pub enum KeyError {
    Io(std::io::Error),
    Malformed(String),
    Declined,
}

impl std::fmt::Display for KeyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            KeyError::Io(e) => write!(f, "signing key io error: {e}"),
            KeyError::Malformed(m) => write!(f, "signing key malformed: {m}"),
            KeyError::Declined => write!(f, "no signing key provided"),
        }
    }
}

impl std::error::Error for KeyError {}

impl From<std::io::Error> for KeyError {
    fn from(e: std::io::Error) -> Self {
        KeyError::Io(e)
    }
}

/// Signs chain heads twice: with Ed25519, and with ML-DSA-65.
///
/// Ed25519 falls to a large quantum computer; ML-DSA is the NIST standard built
/// not to. Both are kept rather than replacing one with the other because
/// ML-DSA is young and its implementations younger — if a flaw turns up in
/// either scheme the other still stands, and a checkpoint is only accepted when
/// both signatures verify.
pub struct Signer_ {
    key: SigningKey,
    pq_key: PqSigningKey<MlDsa65>,
    pq_key_id: String,
}

impl Signer_ {
    /// Builds both keys from the one 32-byte seed in the key file.
    ///
    /// The ML-DSA key is derived rather than stored beside the Ed25519 one, so
    /// there is still a single file to back up and an existing deployment needs
    /// nothing new. The derivation is HMAC-SHA256 keyed with the seed, which
    /// keeps the two keys independent where it matters: breaking Ed25519 yields
    /// its private scalar, and that scalar is a SHA-512 output of the seed, not
    /// the seed. Getting from it to the ML-DSA key would mean inverting a hash.
    fn new(key: SigningKey) -> Self {
        let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes())
            .expect("HMAC-SHA256 accepts a key of any length");
        mac.update(PQ_SEED_LABEL);
        let pq_seed: [u8; 32] = mac.finalize().into_bytes().into();

        let pq_key = PqSigningKey::<MlDsa65>::from_seed(&pq_seed.into());

        let public = pq_key.verifying_key().encode();
        let pq_key_id = format!(
            "{PQ_ALGORITHM}:{}",
            &hex::encode(Sha256::digest(public.as_slice()))[..16]
        );

        Signer_ {
            key,
            pq_key,
            pq_key_id,
        }
    }

    pub fn sign(&self, chain_head: &str) -> String {
        let sig: Signature = self.key.sign(chain_head.as_bytes());
        hex::encode(sig.to_bytes())
    }

    /// Verifies a hex-encoded signature over a chain head. Uses only the
    /// public key, so this same check can be performed by anyone holding it,
    /// such as an external auditor (Obviously, they should not be given the secret).
    pub fn verify(&self, chain_head: &str, signature_hex: &str) -> bool {
        let Ok(bytes) = hex::decode(signature_hex) else {
            return false;
        };

        let Ok(bytes) = <[u8; 64]>::try_from(bytes.as_slice()) else {
            return false;
        };

        let signature = Signature::from_bytes(&bytes);

        self.verifying_key()
            .verify(chain_head.as_bytes(), &signature)
            .is_ok()
    }

    pub fn verifying_key(&self) -> VerifyingKey {
        self.key.verifying_key()
    }

    /// Hex-encoded public key. Is safe to publish to let anyone verify the
    /// chain without holding the secret, such as auditors, for example.
    pub fn public_key_hex(&self) -> String {
        hex::encode(self.verifying_key().to_bytes())
    }

    /// Short identifier for the key
    pub fn key_id(&self) -> String {
        self.public_key_hex()[..16].to_string()
    }

    /// The ML-DSA-65 signature over a chain head, as raw bytes.
    ///
    /// The deterministic variant with an empty context string — FIPS 204's
    /// plainest form, so the result can be checked by any conforming
    /// implementation holding the public key and nothing else. Deterministic
    /// also means signing the same head twice gives the same bytes, which is
    /// what lets a signature be re-made idempotently.
    pub fn sign_pq(&self, chain_head: &str) -> Vec<u8> {
        self.pq_key.sign(chain_head.as_bytes()).encode().to_vec()
    }

    /// Verifies an ML-DSA-65 signature over a chain head. Like `verify`, this
    /// needs only the public key.
    pub fn verify_pq(&self, chain_head: &str, signature: &[u8]) -> bool {
        let Ok(signature) = PqSignature::<MlDsa65>::try_from(signature) else {
            return false;
        };

        self.pq_key
            .verifying_key()
            .verify(chain_head.as_bytes(), &signature)
            .is_ok()
    }

    /// Hex-encoded ML-DSA-65 public key, in FIPS 204's encoding. As safe to
    /// publish as the Ed25519 one.
    pub fn pq_public_key_hex(&self) -> String {
        hex::encode(self.pq_key.verifying_key().encode())
    }

    /// Identifier for the ML-DSA key: the algorithm, then the first 16 hex
    /// characters of the SHA-256 of the public key. Hashed, where the Ed25519
    /// id is a plain prefix, because this public key is 1,952 bytes and only
    /// its first 32 are guaranteed to differ between keys.
    pub fn pq_key_id(&self) -> &str {
        &self.pq_key_id
    }
}

pub fn load_or_create(path: &Path) -> Result<Signer_, KeyError> {
    if path.exists() {
        let key = read_key(path)?;
        tracing::info!(path = %path.display(), "signing key loaded");
        return Ok(Signer_::new(key));
    }

    tracing::warn!(path = %path.display(), "no signing key found");

    if std::io::stdin().is_terminal() {
        if let Some(key) = prompt_for_key()? {
            write_key(path, &key)?;
            tracing::info!(path = %path.display(), "signing key saved");
            return Ok(Signer_::new(key));
        }
    }

    let key = generate();
    write_key(path, &key)?;
    tracing::warn!(
        path = %path.display(),
        "generated a new signing key — back this file up; losing it makes \
         existing chain signatures unverifiable"
    );

    Ok(Signer_::new(key))
}

fn prompt_for_key() -> Result<Option<SigningKey>, KeyError> {
    print!(
        "No signing key at the configured path.\n\
         Paste an existing 64-character hex private key, or press Enter to \
         generate a new one: "
    );
    std::io::stdout().flush()?;

    let mut input = String::new();
    std::io::stdin().read_line(&mut input)?;
    let input = input.trim();

    if input.is_empty() {
        return Ok(None);
    }

    Ok(Some(parse_key(input)?))
}

fn generate() -> SigningKey {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .expect("OS entropy source unavailable — cannot generate a signing key");
    SigningKey::from_bytes(&bytes)
}

fn parse_key(hex_str: &str) -> Result<SigningKey, KeyError> {
    let bytes =
        hex::decode(hex_str).map_err(|e| KeyError::Malformed(format!("not valid hex: {e}")))?;
    let bytes: [u8; 32] = bytes
        .try_into()
        .map_err(|_| KeyError::Malformed("expected 32 bytes (64 hex characters)".into()))?;
    Ok(SigningKey::from_bytes(&bytes))
}

fn read_key(path: &Path) -> Result<SigningKey, KeyError> {
    let contents = std::fs::read_to_string(path)?;
    parse_key(contents.trim())
}

fn write_key(path: &Path, key: &SigningKey) -> Result<(), KeyError> {
    std::fs::write(path, hex::encode(key.to_bytes()))?;
    restrict_permissions(path)?;
    Ok(())
}

#[cfg(unix)]
fn restrict_permissions(path: &Path) -> Result<(), KeyError> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) -> Result<(), KeyError> {
    tracing::warn!("cannot restrict signing key file permissions on this platform");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_and_verify_round_trip() {
        let signer = Signer_::new(generate());
        let head = "abc123";
        let sig = signer.sign(head);
        assert!(signer.verify(head, &sig));
    }

    #[test]
    fn verification_fails_on_altered_head() {
        let signer = Signer_::new(generate());
        let sig = signer.sign("original");
        assert!(!signer.verify("tampered", &sig));
    }

    #[test]
    fn verification_fails_on_malformed_signature() {
        let signer = Signer_::new(generate());
        assert!(!signer.verify("head", "not-hex"));
        assert!(!signer.verify("head", "deadbeef"));
    }

    #[test]
    fn a_different_key_cannot_verify() {
        let a = Signer_::new(generate());
        let b = Signer_::new(generate());
        let sig = a.sign("head");
        assert!(!b.verify("head", &sig));
    }

    /// Frozen known-answer vector, computed independently of this code — by
    /// OpenSSL 3.6, which shares nothing with the implementation used here.
    ///
    /// It pins three things at once, and each would otherwise fail silently:
    /// the derivation of the ML-DSA seed from the key file, key generation, and
    /// the exact signing variant. Drift in any of them leaves new signatures
    /// that verify against themselves and old ones that verify against nothing.
    ///
    /// Reproduce with:
    ///
    /// ```text
    /// seed    = bytes 00..1f                      (the key file, decoded)
    /// pq_seed = hmac_sha256(key=seed, msg=b"raqeebah/checkpoint-signing/ml-dsa-65/v1")
    /// openssl genpkey -algorithm ML-DSA-65 -pkeyopt hexseed:<pq_seed> -out k.pem
    /// openssl pkeyutl -sign -inkey k.pem -rawin -in head.txt -pkeyopt deterministic:1
    /// ```
    #[test]
    fn the_post_quantum_signature_matches_a_frozen_vector() {
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8);
        let signer = Signer_::new(SigningKey::from_bytes(&seed));

        let public = hex::decode(signer.pq_public_key_hex()).unwrap();
        assert_eq!(public.len(), 1952);
        assert_eq!(
            hex::encode(Sha256::digest(&public)),
            "a0bbbff648ae178d0d56c7e85dec76e34cee941e2a7d8e1fb5371d0fc150e980"
        );
        assert_eq!(signer.pq_key_id(), "ml-dsa-65:a0bbbff648ae178d");

        let head = "29fb05e4e08bc745435c7d63c1776c28e931e3e2e62f1dff73cce16b67ed6b86";
        let signature = signer.sign_pq(head);
        assert_eq!(signature.len(), 3309);
        assert_eq!(
            hex::encode(Sha256::digest(&signature)),
            "e25bf8921af65ebd26541b5f90196439bdb3104bfbe9f572d3e9a83759a75087"
        );
        assert!(signer.verify_pq(head, &signature));
    }

    #[test]
    fn post_quantum_sign_and_verify_round_trip() {
        let signer = Signer_::new(generate());
        let sig = signer.sign_pq("abc123");
        assert!(signer.verify_pq("abc123", &sig));
    }

    #[test]
    fn post_quantum_verification_fails_on_altered_head() {
        let signer = Signer_::new(generate());
        let sig = signer.sign_pq("original");
        assert!(!signer.verify_pq("tampered", &sig));
    }

    /// Wrong length, and right length with one bit changed. The second is the
    /// one that matters: it parses, so only the verification itself rejects it.
    #[test]
    fn post_quantum_verification_fails_on_a_malformed_or_altered_signature() {
        let signer = Signer_::new(generate());
        assert!(!signer.verify_pq("head", b""));
        assert!(!signer.verify_pq("head", &[0u8; 64]));

        let mut sig = signer.sign_pq("head");
        sig[100] ^= 1;
        assert!(!signer.verify_pq("head", &sig));
    }

    #[test]
    fn a_different_key_cannot_verify_a_post_quantum_signature() {
        let a = Signer_::new(generate());
        let b = Signer_::new(generate());
        let sig = a.sign_pq("head");
        assert!(!b.verify_pq("head", &sig));
        assert_ne!(a.pq_key_id(), b.pq_key_id());
    }

    /// The Ed25519 key in the file is untouched by the ML-DSA key derived
    /// beside it, so signatures made before that existed still verify.
    #[test]
    fn deriving_the_post_quantum_key_leaves_ed25519_unchanged() {
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8);
        let signer = Signer_::new(SigningKey::from_bytes(&seed));

        // RFC 8032's public key for this seed, from an independent
        // implementation (Python's `cryptography`).
        assert_eq!(
            signer.public_key_hex(),
            "03a107bff3ce10be1d70dd18e74bc09967e4d6309ba50d5f1ddc8664125531b8"
        );
    }
}
