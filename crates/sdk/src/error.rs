use raqeebah_core::CoreError;
use std::fmt;

/// What a call into the SDK can return.
///
/// Short on purpose. Delivery problems — an unreachable server, a throttled
/// service, a rejected event — are *not* here: they happen on a background
/// thread long after the call that produced the event returned, and they go to
/// the [`Reporter`](raqeebah_core::sender::Reporter). What is here is the
/// narrow set of things that can go wrong at the moment you ask.
#[derive(Debug)]
pub enum Error {
    /// The credentials or server URL are wrong on their face, or the server
    /// refused them at `connect`.
    Config(String),
    /// The event could not be written to the buffer.
    Buffer(String),
    /// `connect` could not reach the server to verify the credentials.
    Transport(String),
    /// The background worker is gone — after `shutdown`, or because it died.
    /// Events produced from here on are lost, which is why it is an error
    /// rather than a silent no-op.
    Disconnected,
    /// A flush ran out of time with events still buffered. They are still on
    /// disk (unless buffering is in memory) and go out on the next start.
    FlushTimeout { pending: i64 },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Config(m) => write!(f, "{m}"),
            Error::Buffer(m) => write!(f, "{m}"),
            Error::Transport(m) => write!(f, "{m}"),
            Error::Disconnected => write!(
                f,
                "the Raqeebah worker has stopped; events are no longer being recorded"
            ),
            Error::FlushTimeout { pending } => write!(
                f,
                "the flush timed out with {pending} event(s) still buffered"
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<CoreError> for Error {
    fn from(e: CoreError) -> Self {
        match e {
            CoreError::Config(m) => Error::Config(m),
            CoreError::Buffer(m) => Error::Buffer(m),
            CoreError::Transport(m) => Error::Transport(m),
            CoreError::Io(e) => Error::Buffer(e.to_string()),
            // A server error at `connect` is a credential problem the caller
            // has to fix, not something to retry — the only place core hands
            // one back synchronously is the `whoami` handshake.
            CoreError::Server(e) => Error::Config(e.to_string()),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
