use crate::error::{CoreError, Result, ServerError};
use crate::signing;
use serde::de::DeserializeOwned;
use std::sync::Arc;
use std::time::Duration;
use ureq::tls::{TlsConfig, TlsProvider};
use uuid::Uuid;

/// Bounds the gap between signing a request and the server reading its
/// timestamp header. The server accepts 60 seconds of lag, so a request that
/// takes longer than this would start failing as `stale_timestamp` rather than
/// as the timeout it actually is.
const TOTAL_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

pub struct Transport {
    agent: ureq::Agent,
    base_url: String,
}

pub struct Credential {
    pub service_id: Uuid,
    pub hmac_key: String,
}

/// The provider every connection is made with.
///
/// Passed to ureq explicitly rather than installed as the process default.
/// This crate is linked into other people's applications through the SDK, and
/// a process-wide default is theirs to set, not a library's — while leaving it
/// to whatever default happens to exist would let another dependency decide
/// whether these connections are post-quantum.
///
/// With `prefer-post-quantum` the first group offered, and the one a key share
/// is sent for, is X25519MLKEM768: X25519 and ML-KEM-768 combined, so the
/// session key holds unless both are broken. A server that has no ML-KEM falls
/// back to plain X25519 in the same handshake.
fn crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

impl Transport {
    pub fn new(base_url: &str) -> Self {
        let config = ureq::Agent::config_builder()
            .tls_config(
                TlsConfig::builder()
                    .provider(TlsProvider::Rustls)
                    .unversioned_rustls_crypto_provider(crypto_provider())
                    .build(),
            )
            .timeout_global(Some(TOTAL_TIMEOUT))
            .timeout_connect(Some(CONNECT_TIMEOUT))
            // A non-2xx carries the error envelope that decides whether to
            // retry, bisect or stop. Raised as a transport error it would
            // arrive as a bare status with the body discarded, and every
            // rejection would look alike.
            .http_status_as_error(false)
            .build();

        Transport {
            agent: config.new_agent(),
            base_url: base_url.trim_end_matches('/').to_string(),
        }
    }

    /// Sends a signed request and returns the parsed response.
    ///
    /// The body is signed and sent as the same `&[u8]`. Serializing once and
    /// passing the bytes through is not a micro-optimisation — re-serializing
    /// between the two would sign one document and send another, and every
    /// request would come back `bad_signature`.
    ///
    /// The timestamp is taken here, on every call including retries, because a
    /// signature is only valid inside the server's 60-second window.
    pub fn post_signed<T: DeserializeOwned>(
        &self,
        path: &str,
        credential: &Credential,
        body: &[u8],
    ) -> Result<T> {
        let timestamp = chrono::Utc::now().timestamp();
        let signature = signing::sign(&credential.hmac_key, timestamp, body);

        let response = self
            .agent
            .post(format!("{}{path}", self.base_url))
            .header(
                signing::HEADER_SERVICE_ID,
                credential.service_id.to_string(),
            )
            .header(signing::HEADER_TIMESTAMP, timestamp.to_string())
            .header(signing::HEADER_SIGNATURE, signature)
            .header("content-type", "application/json")
            .send(body);

        self.read(response)
    }

    /// An unauthenticated GET, used only to check that a URL is a Raqeebah
    /// server before it is written to the config.
    pub fn probe(&self, path: &str) -> Result<ServerError> {
        let response = self.agent.get(format!("{}{path}", self.base_url)).call();

        match self.read::<serde_json::Value>(response) {
            // A 200 from an endpoint that requires a session means whatever is
            // at this URL is not a Raqeebah server.
            Ok(_) => Err(CoreError::Transport(format!(
                "{}{path} answered without asking for authentication, \
                 so this does not look like a Raqeebah server.",
                self.base_url
            ))),
            Err(CoreError::Server(e)) => Ok(e),
            Err(other) => Err(other),
        }
    }

    fn read<T: DeserializeOwned>(
        &self,
        response: std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<T> {
        // With `http_status_as_error` off, an `Err` here is a genuine transport
        // failure — DNS, refused connection, TLS, timeout — and never a status.
        let mut response = response.map_err(|e| CoreError::Transport(e.to_string()))?;

        let status = response.status().as_u16();

        // Copied out before the body is read, because `body_mut` borrows the
        // response mutably and the header would no longer be reachable.
        let retry_after = parse_retry_after(
            response
                .headers()
                .get(ureq::http::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok()),
        );

        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|e| CoreError::Transport(format!("could not read the response body: {e}")))?;

        if (200..300).contains(&status) {
            return serde_json::from_str(&body).map_err(|e| {
                CoreError::Transport(format!("could not parse the server's response: {e}"))
            });
        }

        Err(CoreError::Server(parse_error(status, &body, retry_after)))
    }
}

/// Reads the server's error envelope, falling back to something usable.
///
/// Two shapes reach here. Handlers return `{"error", "message"}` JSON; axum's
/// own extractor rejections — a malformed body, a missing content type —
/// return plain text. A reverse proxy in front may return HTML. None of those
/// should turn into a parse failure that hides the status code.
fn parse_error(status: u16, body: &str, retry_after: Option<u32>) -> ServerError {
    #[derive(serde::Deserialize)]
    struct Envelope {
        error: String,
        message: String,
    }

    match serde_json::from_str::<Envelope>(body) {
        Ok(e) => ServerError {
            status,
            code: e.error,
            message: e.message,
            retry_after,
        },
        Err(_) => ServerError {
            status,
            code: String::new(),
            message: summarise(body),
            retry_after,
        },
    }
}

/// Reads `Retry-After` as whole seconds, and refuses to guess.
///
/// HTTP also permits an absolute date. This server never sends one — it emits an
/// integer clamped to `[1, 60]` — but a proxy in front might, and a date parsed
/// wrongly would be worse than no hint at all, so anything that is not a plain
/// non-negative integer is ignored and the sender falls back to its own backoff.
///
/// The ceiling is the sender's own `MAX_BACKOFF`. Honouring an arbitrary value
/// would let a broken or hostile intermediary park a sender for hours by
/// answering with one large number.
fn parse_retry_after(header: Option<&str>) -> Option<u32> {
    const MAX_RETRY_AFTER_SECONDS: u32 = 60;

    header?
        .trim()
        .parse::<u32>()
        .ok()
        .map(|seconds| seconds.min(MAX_RETRY_AFTER_SECONDS))
}

/// Keeps an HTML error page from filling the terminal while still showing
/// enough of it to recognise which proxy produced it.
fn summarise(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return "the server returned no explanation".to_string();
    }
    let mut short: String = trimmed.chars().take(200).collect();
    if trimmed.chars().nth(200).is_some() {
        short.push('…');
    }
    short
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_error_envelope_is_read_when_present() {
        let e = parse_error(
            403,
            r#"{"error":"service_revoked","message":"service is revoked"}"#,
            None,
        );
        assert_eq!(e.code, "service_revoked");
        assert_eq!(e.status, 403);
        assert_eq!(e.message, "service is revoked");
    }

    /// axum's extractor rejections are plain text, and a proxy's are HTML.
    /// Neither may swallow the status code, because the status is what the
    /// caller still has to act on.
    #[test]
    fn a_non_json_error_body_still_yields_the_status() {
        let e = parse_error(
            415,
            "Expected request with `Content-Type: application/json`",
            None,
        );
        assert_eq!(e.status, 415);
        assert!(e.code.is_empty());
        assert!(e.message.contains("Content-Type"));

        assert_eq!(
            parse_error(502, "", None).message,
            "the server returned no explanation"
        );
    }

    #[test]
    fn a_long_error_page_is_summarised() {
        let html = "<html>".to_string() + &"x".repeat(5000);
        let e = parse_error(502, &html, None);
        assert!(e.message.len() < 400);
        assert!(e.message.ends_with('…'));
    }

    /// The server sends whole seconds, so that is what is read.
    #[test]
    fn a_retry_after_in_seconds_is_read() {
        assert_eq!(parse_retry_after(Some("7")), Some(7));
        assert_eq!(parse_retry_after(Some("  7  ")), Some(7));
        assert_eq!(parse_retry_after(Some("1")), Some(1));
        assert_eq!(
            parse_error(
                429,
                r#"{"error":"rate_limited","message":"slow down"}"#,
                Some(3)
            )
            .retry_after,
            Some(3)
        );
    }

    /// HTTP also permits a date, and a proxy in front may send one. Guessing at
    /// it would be worse than having no hint: the sender's own backoff is a
    /// sound fallback, and a misparsed date is not.
    #[test]
    fn anything_that_is_not_whole_seconds_is_ignored() {
        for header in [
            "Wed, 21 Oct 2026 07:28:00 GMT",
            "",
            "soon",
            "-5",
            "1.5",
            "1s",
        ] {
            assert_eq!(parse_retry_after(Some(header)), None, "{header:?}");
        }
        assert_eq!(parse_retry_after(None), None);
    }

    /// A broken or hostile intermediary must not be able to park a sender for
    /// hours by answering with one large number.
    #[test]
    fn an_absurd_retry_after_is_clamped() {
        assert_eq!(parse_retry_after(Some("86400")), Some(60));
        assert_eq!(parse_retry_after(Some("4294967295")), Some(60));
        // Past the range of the type entirely, so it does not parse at all.
        assert_eq!(parse_retry_after(Some("99999999999999999999")), None);
    }

    /// The whole reason for the provider. If a dependency bump or a feature
    /// change quietly put a classical group back in front, nothing else would
    /// fail: connections would keep working, only without the property.
    #[test]
    fn the_post_quantum_key_exchange_is_offered_first() {
        let provider = crypto_provider();
        let first = provider.kx_groups.first().expect("no key exchange groups");
        assert_eq!(first.name(), rustls::NamedGroup::X25519MLKEM768);
    }

    #[test]
    fn the_base_url_loses_its_trailing_slash() {
        let t = Transport::new("https://example.com/");
        assert_eq!(t.base_url, "https://example.com");
    }
}
