use crate::cli::Run;
use crate::config;
use crate::error::{CliError, EXIT_NOT_EXECUTABLE, EXIT_NOT_FOUND, Result};
use crate::event::{self, Event, FINISHED, INIT, SUCCESS};
use crate::lines::Splitter;
use crate::signals;
use raqeebah_core::buffer::Buffer;
use raqeebah_core::sender;
use raqeebah_core::transport::{Credential, Transport};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How a child ended, in a form that can be constructed in a test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildEnd {
    Code(i32),
    Signal(i32),
}

/// Maps the child's end to a lifecycle status and the wrapper's exit code.
///
/// Exit 0 is success by universal convention, so it is reported as such.
/// Everything else is `finished`: plenty of programs exit non-zero without
/// failing — grep finds nothing, diff finds a difference — and the wrapper has
/// no way to know which kind of program it is wrapping. Calling those failures
/// would be an assertion it cannot support, and it would go into an
/// append-only chain.
pub fn outcome(end: ChildEnd) -> (&'static str, i32) {
    match end {
        ChildEnd::Code(0) => (SUCCESS, 0),
        ChildEnd::Code(code) => (FINISHED, code),
        // The shell convention, so `$?` reads the same through the wrapper as
        // it would without it.
        ChildEnd::Signal(sig) => (FINISHED, 128 + sig),
    }
}

pub fn execute(args: Run) -> Result<i32> {
    let config = config::load()?;
    let url = config.server_url()?.to_string();
    let credentials = config.credentials(&args.project, &args.process)?.clone();

    // Everything that can fail does so before the child exists. A wrapper that
    // spawns first and then dies on a config error leaves the child running
    // with nobody watching it.
    let buffer = Buffer::open(&config::buffer_dir()?, credentials.service_id)?;
    buffer.sweep_expired()?;

    let evicted = buffer.evict()?;
    if evicted > 0 {
        eprintln!("raqeebah: {evicted} buffered events were too old to send and were discarded.");
    }

    let backlog = buffer.pending()?;
    if backlog > 0 {
        eprintln!("raqeebah: {backlog} events buffered from a previous run; sending.");
    }

    let dropped_before = buffer.dropped_events()?;
    let run_id = uuid::Uuid::new_v4().to_string();
    let sequence = Arc::new(AtomicU64::new(0));
    let buffer = Arc::new(Mutex::new(buffer));

    enqueue(
        &buffer,
        &sequence,
        event::lifecycle(&run_id, next(&sequence), INIT, init_metadata(&args.command)),
    );

    let sender = sender::spawn(
        buffer.clone(),
        Transport::new(&url),
        Credential {
            service_id: credentials.service_id,
            hmac_key: credentials.hmac_key(),
        },
        std::sync::Arc::new(crate::reporter::Stderr),
    );

    let interrupted = signals::install();

    let mut child = match Command::new(&args.command[0])
        .args(&args.command[1..])
        // Inherited, so an interactive child keeps its stdin.
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            let failure = spawn_error(&args.command[0], e);

            // A run that announced itself and then said nothing more is
            // indistinguishable from one still in progress. "The binary is
            // missing" is precisely what someone watching a cron job needs to
            // see, so it is recorded rather than only printed here.
            enqueue(
                &buffer,
                &sequence,
                event::lifecycle(
                    &run_id,
                    next(&sequence),
                    FINISHED,
                    json!({
                        "exit_code": failure.exit_code(),
                        "error": failure.to_string(),
                    }),
                ),
            );

            sender.flush_and_join(Duration::from_secs(args.flush_timeout));
            if let Ok(buffer) = buffer.lock() {
                let _ = buffer.release_all();
            }
            return Err(failure);
        }
    };

    signals::set_child(child.id());

    let stdout = child.stdout.take().expect("stdout was piped");
    let stderr = child.stderr.take().expect("stderr was piped");

    let pumps = vec![
        pump(
            stdout,
            Sink::Stdout,
            &buffer,
            &sequence,
            &run_id,
            args.max_line_bytes,
        ),
        pump(
            stderr,
            Sink::Stderr,
            &buffer,
            &sequence,
            &run_id,
            args.max_line_bytes,
        ),
    ];

    let status = child.wait();
    signals::clear_child();

    for pump in pumps {
        // A reader that panicked has already cost us its remaining output.
        // Losing the wrapper as well — after the child has run to completion —
        // would turn a monitoring bug into a failed job.
        if pump.join().is_err() {
            eprintln!("raqeebah: an output reader stopped early; some lines may be missing.");
        }
    }

    let end = match status {
        Ok(status) => child_end(status),
        Err(e) => {
            eprintln!("raqeebah: could not wait for the command ({e}).");
            ChildEnd::Code(crate::error::EXIT_RAQEEBAH_FAILED)
        }
    };

    let (status_name, exit_code) = outcome(end);

    let dropped = buffer
        .lock()
        .ok()
        .and_then(|b| b.dropped_events().ok())
        .unwrap_or(dropped_before)
        .saturating_sub(dropped_before);

    enqueue(
        &buffer,
        &sequence,
        event::lifecycle(
            &run_id,
            next(&sequence),
            status_name,
            terminal_metadata(end, dropped),
        ),
    );

    // Never skipped on the signal path — an interrupted run is exactly when the
    // terminal event matters most.
    let gave_up = sender.gave_up();
    sender.flush_and_join(Duration::from_secs(args.flush_timeout));

    if let Ok(buffer) = buffer.lock() {
        let _ = buffer.release_all();

        // The command's own result is unaffected and its exit code still
        // propagates — but saying nothing here would let a run that recorded
        // nothing look exactly like one that recorded everything.
        if gave_up && let Ok(pending) = buffer.pending() {
            eprintln!("raqeebah: {pending} events from this run are buffered and were not sent.");
        }
    }

    if interrupted.load(Ordering::SeqCst) {
        eprintln!("raqeebah: interrupted; buffered events were flushed.");
    }

    Ok(exit_code)
}

#[derive(Clone, Copy)]
enum Sink {
    Stdout,
    Stderr,
}

/// Reads one pipe: to the terminal first, to the buffer second.
///
/// The ordering is the whole reason this feels like a transparent prefix.
/// Writing to the terminal before touching SQLite means the child's output
/// appears at the moment it would have without the wrapper, and a slow disk
/// delays the record rather than the display.
///
/// stdout and stderr are merged into one event stream with no marker
/// distinguishing them, but they are still forwarded to their own descriptors,
/// so redirection at the call site behaves exactly as it would unwrapped.
fn pump<R: Read + Send + 'static>(
    mut source: R,
    sink: Sink,
    buffer: &Arc<Mutex<Buffer>>,
    sequence: &Arc<AtomicU64>,
    run_id: &str,
    max_line_bytes: usize,
) -> std::thread::JoinHandle<()> {
    let buffer = buffer.clone();
    let sequence = sequence.clone();
    let run_id = run_id.to_string();

    std::thread::spawn(move || {
        let mut splitter = Splitter::new(max_line_bytes);
        let mut chunk = [0u8; 64 * 1024];

        loop {
            let n = match source.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };

            forward(sink, &chunk[..n]);

            for line in splitter.feed(&chunk[..n]) {
                enqueue(
                    &buffer,
                    &sequence,
                    event::from_line(&run_id, next(&sequence), line),
                );
            }
        }

        if let Some(line) = splitter.finish() {
            enqueue(
                &buffer,
                &sequence,
                event::from_line(&run_id, next(&sequence), line),
            );
        }
    })
}

fn forward(sink: Sink, bytes: &[u8]) {
    match sink {
        Sink::Stdout => {
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(bytes);
            let _ = out.flush();
        }
        Sink::Stderr => {
            let mut err = std::io::stderr().lock();
            let _ = err.write_all(bytes);
            let _ = err.flush();
        }
    }
}

fn next(sequence: &AtomicU64) -> u64 {
    sequence.fetch_add(1, Ordering::SeqCst)
}

/// A buffer write that fails must not take the run with it. The child is
/// running; the most useful thing left to do is say so and keep going.
fn enqueue(buffer: &Arc<Mutex<Buffer>>, _sequence: &AtomicU64, event: Event) {
    let Ok(buffer) = buffer.lock() else {
        return;
    };
    if let Err(e) = buffer.enqueue(&event) {
        eprintln!("raqeebah: {e}");
    }
}

fn init_metadata(command: &[String]) -> Value {
    json!({
        "command": command,
        "cwd": std::env::current_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        "pid": std::process::id(),
    })
}

fn terminal_metadata(end: ChildEnd, dropped: u64) -> Value {
    let mut metadata = serde_json::Map::new();

    match end {
        ChildEnd::Code(code) => {
            metadata.insert("exit_code".into(), json!(code));
        }
        ChildEnd::Signal(sig) => {
            metadata.insert("exit_code".into(), json!(128 + sig));
            metadata.insert("signal".into(), json!(sig));
        }
    }

    // Recorded in the chain, not just on stderr. A reader months later can see
    // that lines are missing rather than inferring a quiet gap.
    if dropped > 0 {
        metadata.insert("dropped_events".into(), json!(dropped));
    }

    Value::Object(metadata)
}

#[cfg(unix)]
fn child_end(status: std::process::ExitStatus) -> ChildEnd {
    use std::os::unix::process::ExitStatusExt;
    match (status.code(), status.signal()) {
        (Some(code), _) => ChildEnd::Code(code),
        (None, Some(sig)) => ChildEnd::Signal(sig),
        // Neither a code nor a signal is not a case the OS produces, but the
        // types allow it and a panic here would be absurd.
        (None, None) => ChildEnd::Code(crate::error::EXIT_RAQEEBAH_FAILED),
    }
}

#[cfg(not(unix))]
fn child_end(status: std::process::ExitStatus) -> ChildEnd {
    ChildEnd::Code(status.code().unwrap_or(crate::error::EXIT_RAQEEBAH_FAILED))
}

/// Distinguishes "no such command" from "found it but could not run it",
/// following the shell's convention so the caller can tell them apart.
fn spawn_error(program: &str, e: std::io::Error) -> CliError {
    let code = match e.kind() {
        std::io::ErrorKind::NotFound => EXIT_NOT_FOUND,
        std::io::ErrorKind::PermissionDenied => EXIT_NOT_EXECUTABLE,
        _ => crate::error::EXIT_RAQEEBAH_FAILED,
    };
    CliError::Spawn {
        program: program.to_string(),
        source: e.to_string(),
        code,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exit 0 is the only unambiguous outcome, and the only one reported as a
    /// success.
    #[test]
    fn a_zero_exit_is_success_and_everything_else_is_finished() {
        assert_eq!(outcome(ChildEnd::Code(0)), (SUCCESS, 0));
        assert_eq!(outcome(ChildEnd::Code(1)), (FINISHED, 1));
        assert_eq!(outcome(ChildEnd::Code(3)), (FINISHED, 3));
        // grep exits 1 when it matched nothing. That is not a failure, and the
        // wrapper must not call it one.
        assert_eq!(outcome(ChildEnd::Code(1)).0, FINISHED);
    }

    #[test]
    fn a_signalled_child_reports_the_shells_exit_code() {
        assert_eq!(outcome(ChildEnd::Signal(2)), (FINISHED, 130)); // Ctrl-C
        assert_eq!(outcome(ChildEnd::Signal(15)), (FINISHED, 143)); // SIGTERM
        assert_eq!(outcome(ChildEnd::Signal(9)), (FINISHED, 137)); // SIGKILL
    }

    /// The exit code is what makes a `finished` event readable — 137 (OOM kill)
    /// and 2 (usage error) mean entirely different things.
    #[test]
    fn the_terminal_event_carries_the_exit_code() {
        assert_eq!(
            terminal_metadata(ChildEnd::Code(3), 0)["exit_code"],
            json!(3)
        );
        assert!(
            terminal_metadata(ChildEnd::Code(3), 0)
                .get("signal")
                .is_none()
        );

        let signalled = terminal_metadata(ChildEnd::Signal(9), 0);
        assert_eq!(signalled["exit_code"], json!(137));
        assert_eq!(signalled["signal"], json!(9));
    }

    #[test]
    fn dropped_events_are_recorded_in_the_chain_only_when_there_were_any() {
        assert!(
            terminal_metadata(ChildEnd::Code(0), 0)
                .get("dropped_events")
                .is_none()
        );
        assert_eq!(
            terminal_metadata(ChildEnd::Code(0), 12)["dropped_events"],
            json!(12)
        );
    }

    #[test]
    fn init_metadata_names_the_command_that_was_run() {
        let metadata = init_metadata(&["python".to_string(), "app.py".to_string()]);
        assert_eq!(metadata["command"], json!(["python", "app.py"]));
        assert!(metadata["pid"].is_number());
    }

    #[test]
    fn a_missing_command_is_distinguished_from_one_that_cannot_run() {
        let missing = spawn_error(
            "nope",
            std::io::Error::new(std::io::ErrorKind::NotFound, "x"),
        );
        assert!(matches!(missing, CliError::Spawn { code, .. } if code == EXIT_NOT_FOUND));

        let denied = spawn_error(
            "script.sh",
            std::io::Error::new(std::io::ErrorKind::PermissionDenied, "x"),
        );
        assert!(matches!(denied, CliError::Spawn { code, .. } if code == EXIT_NOT_EXECUTABLE));
    }
}
