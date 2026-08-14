use raqeebah_core::CoreError;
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
    Usage(String),
    /// Something went wrong in the delivery machinery — the buffer, the
    /// transport, or the server's answer. Carried rather than flattened so the
    /// CLI keeps one error type at its boundary without restating what
    /// `raqeebah-core` already says well.
    Core(CoreError),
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
            CliError::Usage(m) => write!(f, "{m}"),
            CliError::Core(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for CliError {}

impl From<std::io::Error> for CliError {
    fn from(e: std::io::Error) -> Self {
        CliError::Io(e)
    }
}

/// The bridge that keeps every existing `?` working. Core's functions return
/// `raqeebah_core::Result`, and the CLI's return `Result`; without this, the
/// extraction would have meant touching every call site in `run.rs`, `watch.rs`
/// and `init.rs`.
impl From<CoreError> for CliError {
    fn from(e: CoreError) -> Self {
        CliError::Core(e)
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

#[cfg(test)]
mod tests {
    use super::*;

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
