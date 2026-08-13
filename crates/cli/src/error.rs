use std::fmt;
use std::path::PathBuf;

/// Raqeebah's own failures use the range `env(1)` and `timeout(1)` reserve for
/// exactly this. A wrapper that exits 1 on a config error is indistinguishable
/// from a child that exited 1, and the caller has no way to tell whether the
/// command ran at all.
pub const EXIT_RAQEEBAH_FAILED: i32 = 125;
pub const EXIT_NOT_EXECUTABLE: i32 = 126;
pub const EXIT_NOT_FOUND: i32 = 127;

#[derive(Debug)]
pub enum CliError {
    /// No credentials for this project/process pair. Carries everything needed
    /// to print the command that fixes it — never silently registers anything.
    NotConfigured {
        project: String,
        process: String,
        configured: Vec<(String, String)>,
        path: PathBuf,
    },
    NoServer,
    AlreadyConfigured {
        project: String,
        process: String,
    },
    /// The command could not be started. Carries the exit code the shell would
    /// use, so a caller can tell "no such command" from "it ran and failed".
    Spawn {
        program: String,
        source: String,
        code: i32,
    },
    Config(String),
    Io(std::io::Error),
    Buffer(String),
    Server(ServerError),
    Transport(String),
    Usage(String),
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CliError::NotConfigured {
                project,
                process,
                configured,
                path,
            } => {
                write!(
                    f,
                    "no credentials for project '{project}', process '{process}'.\n\n\
                     Register the service in the Raqeebah dashboard, then run:\n\n    \
                     raqeebah init service {project} {process} --service-id <SERVICE_ID>\n"
                )?;
                // Listing what *is* configured turns a typo from a puzzle into
                // a glance. An empty config is its own answer, so say that
                // rather than printing a heading over nothing.
                if configured.is_empty() {
                    write!(f, "\nNo services are configured in {}.", path.display())
                } else {
                    write!(f, "\nConfigured pairs in {}:", path.display())?;
                    for (p, q) in configured {
                        write!(f, "\n    {p} / {q}")?;
                    }
                    Ok(())
                }
            }
            CliError::NoServer => write!(
                f,
                "no server configured.\n\n    \
                 raqeebah init server https://raqeebah.example.com"
            ),
            CliError::AlreadyConfigured { project, process } => write!(
                f,
                "'{project} / {process}' is already configured. \
                 Pass --force to replace its credentials."
            ),
            CliError::Spawn {
                program, source, ..
            } => write!(f, "could not run '{program}': {source}"),
            CliError::Config(m) => write!(f, "{m}"),
            CliError::Io(e) => write!(f, "{e}"),
            CliError::Buffer(m) => write!(f, "{m}"),
            CliError::Server(e) => write!(f, "{e}"),
            CliError::Transport(m) => write!(f, "{m}"),
            CliError::Usage(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for CliError {}

impl From<std::io::Error> for CliError {
    fn from(e: std::io::Error) -> Self {
        CliError::Io(e)
    }
}

impl From<ServerError> for CliError {
    fn from(e: ServerError) -> Self {
        CliError::Server(e)
    }
}

impl CliError {
    /// What the process should exit with.
    ///
    /// A spawn failure reports the shell's own code so the caller can tell a
    /// missing command from one that ran; everything else is Raqeebah's own
    /// failure and must not be mistaken for the child's.
    pub fn exit_code(&self) -> i32 {
        match self {
            CliError::Spawn { code, .. } => *code,
            _ => EXIT_RAQEEBAH_FAILED,
        }
    }
}

pub type Result<T> = std::result::Result<T, CliError>;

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
        // `Retry-After`, which this does not yet read; the backoff below is
        // already jittered and capped at a minute, so honouring the header
        // would be a refinement rather than a fix.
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

    #[test]
    fn the_not_configured_message_names_the_command_that_fixes_it() {
        let e = CliError::NotConfigured {
            project: "acme-billing".into(),
            process: "nightly-invoices".into(),
            configured: vec![("acme-billing".into(), "api".into())],
            path: PathBuf::from("/home/x/.config/raqeebah/config.toml"),
        };
        let rendered = e.to_string();
        assert!(rendered.contains(
            "raqeebah init service acme-billing nightly-invoices --service-id <SERVICE_ID>"
        ));
        assert!(rendered.contains("acme-billing / api"));
    }

    #[test]
    fn an_empty_config_says_so_rather_than_heading_an_empty_list() {
        let e = CliError::NotConfigured {
            project: "p".into(),
            process: "q".into(),
            configured: Vec::new(),
            path: PathBuf::from("/tmp/config.toml"),
        };
        assert!(e.to_string().contains("No services are configured"));
    }
}
