use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use std::io::{IsTerminal, Write};
use std::path::Path;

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

pub struct Signer_ {
    key: SigningKey,
}

impl Signer_ {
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
}

pub fn load_or_create(path: &Path) -> Result<Signer_, KeyError> {
    if path.exists() {
        let key = read_key(path)?;
        tracing::info!(path = %path.display(), "signing key loaded");
        return Ok(Signer_ { key });
    }

    tracing::warn!(path = %path.display(), "no signing key found");

    if std::io::stdin().is_terminal() {
        if let Some(key) = prompt_for_key()? {
            write_key(path, &key)?;
            tracing::info!(path = %path.display(), "signing key saved");
            return Ok(Signer_ { key });
        }
    }

    let key = generate();
    write_key(path, &key)?;
    tracing::warn!(
        path = %path.display(),
        "generated a new signing key — back this file up; losing it makes \
         existing chain signatures unverifiable"
    );

    Ok(Signer_ { key })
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
        let signer = Signer_ { key: generate() };
        let head = "abc123";
        let sig = signer.sign(head);
        assert!(signer.verify(head, &sig));
    }

    #[test]
    fn verification_fails_on_altered_head() {
        let signer = Signer_ { key: generate() };
        let sig = signer.sign("original");
        assert!(!signer.verify("tampered", &sig));
    }

    #[test]
    fn verification_fails_on_malformed_signature() {
        let signer = Signer_ { key: generate() };
        assert!(!signer.verify("head", "not-hex"));
        assert!(!signer.verify("head", "deadbeef"));
    }

    #[test]
    fn a_different_key_cannot_verify() {
        let a = Signer_ { key: generate() };
        let b = Signer_ { key: generate() };
        let sig = a.sign("head");
        assert!(!b.verify("head", &sig));
    }
}
