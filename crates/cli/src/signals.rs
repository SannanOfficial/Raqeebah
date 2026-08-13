use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

/// Set once a termination signal has been seen.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// The child's pid, published so the handler can forward to it. Zero until a
/// child exists.
static CHILD_PID: AtomicI32 = AtomicI32::new(0);

/// Installs the termination handler.
///
/// The handler forwards to the child and returns; it must never exit the
/// process. If the wrapper died on Ctrl-C it would abandon the buffer — losing
/// exactly the events that explain why the run was interrupted — and orphan the
/// process it was wrapping.
///
/// A second signal is the escape hatch: it kills the child outright, for a
/// program that ignores termination.
pub fn install() -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));

    let handler_flag = flag.clone();
    let result = ctrlc::set_handler(move || {
        let second = INTERRUPTED.swap(true, Ordering::SeqCst);
        handler_flag.store(true, Ordering::SeqCst);

        let pid = CHILD_PID.load(Ordering::SeqCst);
        if pid != 0 {
            forward(pid, second);
        }
    });

    if let Err(e) = result {
        // Not fatal. Without a handler, Ctrl-C terminates the wrapper and the
        // buffered events wait for the next run — degraded, not lost.
        eprintln!("raqeebah: could not install a signal handler ({e}); Ctrl-C will not flush.");
    }

    flag
}

pub fn set_child(pid: u32) {
    CHILD_PID.store(pid as i32, Ordering::SeqCst);
}

pub fn clear_child() {
    CHILD_PID.store(0, Ordering::SeqCst);
}

/// Forwards termination to the child.
///
/// The child is left in the wrapper's process group, so a terminal Ctrl-C has
/// already delivered SIGINT to it and this is a second delivery. Most programs
/// are indifferent. The alternative — `setpgid` so the wrapper is the only
/// forwarder — takes the child out of the terminal's job control, which for a
/// tool whose whole claim is transparency is the worse trade. `dumb-init` draws
/// the same line with its `--single-child` flag.
#[cfg(unix)]
fn forward(pid: i32, second: bool) {
    let signal = if second { libc::SIGKILL } else { libc::SIGTERM };
    // Safety: kill(2) with a pid this process spawned. A failure means the
    // child is already gone, which needs no handling.
    unsafe {
        libc::kill(pid, signal);
    }
}

/// Windows has no way to forward a graceful termination to another process.
///
/// A console `CTRL_C_EVENT` already reaches the child because it shares this
/// console's process group, so the ordinary case works without help. There is
/// nothing to do for the rest.
#[cfg(not(unix))]
fn forward(_pid: i32, _second: bool) {}
