use std::fmt;

/// What can go wrong between an event being built and the server acknowledging
/// it.
///
/// Deliberately narrower than the CLI's error type. There is no variant here
/// for a missing config file or a command that would not start, because this
/// crate has no opinion about where credentials come from or what is producing
/// events — a caller wraps this in whatever error type its own front end needs.
#[derive(Debug)]
pub enum CoreError {
    /// A credential that is wrong on its face, caught before any network call.
    Config(String),
    Io(std::io::Error),
    Buffer(String),
    Server(ServerError),
    Transport(String),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::Config(m) => write!(f, "{m}"),
            CoreError::Io(e) => write!(f, "{e}"),
            CoreError::Buffer(m) => write!(f, "{m}"),
            CoreError::Server(e) => write!(f, "{e}"),
            CoreError::Transport(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for CoreError {}

impl From<std::io::Error> for CoreError {
    fn from(e: std::io::Error) -> Self {
        CoreError::Io(e)
    }
}

impl From<ServerError> for CoreError {
    fn from(e: ServerError) -> Self {
        CoreError::Server(e)
    }
}

pub type Result<T> = std::result::Result<T, CoreError>;

/// The server's error envelope: `{"error": "<code>", "message": "<text>"}`.
///
/// `code` is kept as a string rather than an enum. An unrecognised code from a
/// newer server should classify as retryable and be reported verbatim, not
/// fail to parse.
#[derive(Debug, Clone)]
pub struct ServerError {
    pub status: u16,
    pub code: String,
    pub message: String,
    /// What the server's `Retry-After` asked for, in whole seconds.
    ///
    /// Only a `429` carries one, so this is `None` everywhere else — including
    /// on a transport failure, which has no response to read a header from.
    pub retry_after: Option<u32>,
}

impl fmt::Display for ServerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({}): {}", self.code, self.status, self.message)
    }
}

impl std::error::Error for ServerError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disposition {
    /// Try again later. The events stay in the buffer.
    Retry,
    /// Stop sending. Retrying cannot help, and the credential needs a human.
    Fatal,
    /// The server refused this batch's *content*. Retrying it unchanged would
    /// fail identically and block everything behind it, so it gets bisected
    /// down to the offending event.
    Malformed,
}

/// How the sender should treat a server response.
///
/// The three wrong answers this exists to prevent: retrying a bad signature
/// forever, dropping events because the database was briefly down, and letting
/// one malformed event wedge the queue permanently.
pub fn classify(status: u16, code: &str) -> Disposition {
    match code {
        // A credential problem. No amount of waiting fixes a wrong key, and
        // retrying a rejected signature just burns the buffer's lifetime.
        "invalid_api_key" | "bad_signature" | "service_revoked" | "unauthenticated"
        | "forbidden" | "not_found" => Disposition::Fatal,

        // The clock, not the credential. Worth one re-signed attempt — and
        // worth continuing after that, because NTP may well fix it while the
        // events sit in the buffer.
        "stale_timestamp" => Disposition::Retry,

        // The server meters ingestion per service, so this is now an ordinary
        // answer rather than an exotic one: it means "too fast", not "wrong".
        // Retrying is what keeps a throttled sender lossless — the events stay
        // buffered and go out once the bucket refills. The response carries a
        // `Retry-After` saying exactly how long that is, which the sender reads
        // from `ServerError::retry_after` and waits out instead of guessing.
        "rate_limited" => Disposition::Retry,

        "bad_request" => Disposition::Malformed,

        _ if (500..600).contains(&status) => Disposition::Retry,

        // An unparseable or unfamiliar response. A proxy error page reads like
        // this, and those are transient.
        _ => Disposition::Retry,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_failures_are_fatal() {
        for code in [
            "invalid_api_key",
            "bad_signature",
            "service_revoked",
            "unauthenticated",
            "forbidden",
            "not_found",
        ] {
            assert_eq!(
                classify(401, code),
                Disposition::Fatal,
                "{code} must not be retried forever"
            );
        }
    }

    #[test]
    fn transient_failures_retry() {
        assert_eq!(classify(429, "rate_limited"), Disposition::Retry);
        assert_eq!(classify(401, "stale_timestamp"), Disposition::Retry);
        assert_eq!(classify(500, "internal_error"), Disposition::Retry);
        assert_eq!(classify(502, ""), Disposition::Retry);
        assert_eq!(
            classify(503, "unrecognised_future_code"),
            Disposition::Retry
        );
    }

    #[test]
    fn bad_request_is_malformed_not_fatal_or_retryable() {
        // Retrying wedges the queue; treating it as fatal discards a whole
        // buffer over one oversized line. Neither is right.
        assert_eq!(classify(400, "bad_request"), Disposition::Malformed);
    }
}
