use crate::cli::Watch;
use crate::config;
use crate::error::{CliError, Result};
use crate::event::{self, Event, FINISHED, INIT};
use crate::lines::Splitter;
use crate::signals;
use raqeebah_core::buffer::Buffer;
use raqeebah_core::sender;
use raqeebah_core::transport::{Credential, Transport};
use serde_json::json;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Replaying more than this without being asked is almost certainly not what
/// someone wanted, so `--from-start` says what it is about to do.
const LARGE_FILE_BYTES: u64 = 8 * 1024 * 1024;

/// Identifies a file independently of its name, so a rotation is visible even
/// though the path has not changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileId(u128);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Same file, more content: read on from the current offset.
    ReadOn,
    /// Same file, shorter than we had read: a new generation was written in
    /// place. Start again from the beginning.
    Restart,
    /// A different file is at this path now. Finish the old handle first, then
    /// take the new one from the beginning.
    Rotated,
    /// Nothing there yet. The window between `mv` and `create` is ordinary, not
    /// an error.
    Wait,
    /// Same file, same length. The common case.
    Idle,
}

/// Decides what a poll means, given what the previous one saw.
///
/// `position` is the read cursor in the current file, not the persisted
/// offset — the two differ by whatever incomplete line is held in the splitter,
/// and it is the cursor that says whether the file has shrunk beneath us.
///
/// Pure, so all five cases are testable without touching a filesystem — and the
/// four that are not `Idle` are precisely the ones that are hard to reproduce
/// on demand.
///
/// Length alone cannot see a file that was truncated and refilled past the
/// cursor between two polls — that reads as an ordinary append. `Tail::
/// content_replaced` covers that case by looking at the bytes themselves, and
/// the caller upgrades the verdict to `Restart` when it fires.
pub fn transition(
    previous_id: Option<FileId>,
    position: u64,
    current: Option<(FileId, u64)>,
) -> Action {
    let Some((id, len)) = current else {
        return Action::Wait;
    };

    let Some(previous_id) = previous_id else {
        return Action::ReadOn;
    };

    if previous_id != id {
        return Action::Rotated;
    }

    // Shorter than what we have already read means the content was replaced,
    // not appended to — `> file` and logrotate's copytruncate both land here.
    // Reading on from the old cursor would skip the whole new generation.
    if len < position {
        return Action::Restart;
    }

    if len > position {
        return Action::ReadOn;
    }

    Action::Idle
}

pub fn execute(args: Watch) -> Result<i32> {
    let config = config::load()?;
    let url = config.server_url()?.to_string();
    let credentials = config.credentials(&args.project, &args.process)?.clone();

    let buffer = Buffer::open(&config::buffer_dir()?, credentials.service_id)?;
    buffer.sweep_expired()?;
    // Said out loud, as `run` says it. Discarding the count here meant `watch`
    // dropped events in silence while the other subcommand reported them.
    let evicted = buffer.evict()?;
    if evicted > 0 {
        eprintln!("raqeebah: {evicted} buffered events were too old to send and were discarded.");
    }

    let state_key = format!("watch:{}", args.file.display());
    let resumed = buffer
        .get_meta(&state_key)?
        .and_then(|v| v.parse::<u64>().ok());

    let start = starting_offset(&args, resumed)?;

    let run_id = uuid::Uuid::new_v4().to_string();
    let sequence = Arc::new(AtomicU64::new(0));
    let buffer = Arc::new(Mutex::new(buffer));

    let from = match (resumed, args.from_start) {
        (Some(_), _) => "offset",
        (None, true) => "start",
        (None, false) => "end",
    };

    enqueue(
        &buffer,
        event::lifecycle(
            &run_id,
            next(&sequence),
            INIT,
            json!({
                "path": args.file.display().to_string(),
                "mode": "watch",
                "from": from,
            }),
        ),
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

    let lines = follow(
        &args,
        start,
        &state_key,
        &run_id,
        &sequence,
        &buffer,
        &interrupted,
    );

    // A watch does not succeed — it stops. Reporting `success` would assert
    // that following a file to the moment someone pressed Ctrl-C was a good
    // outcome, which is not a claim the data supports.
    //
    // Killed with SIGKILL there is no terminal event at all, and the run reads
    // as `open` — "no terminal event" — which is exactly right.
    enqueue(
        &buffer,
        event::lifecycle(
            &run_id,
            next(&sequence),
            FINISHED,
            json!({ "reason": "signal", "lines": lines }),
        ),
    );

    sender.flush_and_join(Duration::from_secs(args.flush_timeout));

    if let Ok(buffer) = buffer.lock() {
        let _ = buffer.release_all();
    }

    Ok(0)
}

/// Where to begin.
///
/// From the end by default. Replaying a historical file into an append-only
/// chain is irreversible, potentially enormous, and misdated — events carry the
/// time they were read, not the time the line was written, so a year of history
/// would arrive stamped today.
///
/// A persisted offset wins over both, because that is the whole reason to
/// persist one: lines written while the watcher was down are still captured.
fn starting_offset(args: &Watch, resumed: Option<u64>) -> Result<u64> {
    let length = match std::fs::metadata(&args.file) {
        Ok(metadata) => metadata.len(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            eprintln!(
                "raqeebah: {} does not exist yet; waiting for it.",
                args.file.display()
            );
            return Ok(0);
        }
        Err(e) => {
            return Err(CliError::Config(format!(
                "could not read {}: {e}",
                args.file.display()
            )));
        }
    };

    if let Some(offset) = resumed {
        // A file shorter than the stored offset was replaced while we were
        // away; the offset means nothing against the new content.
        return Ok(if offset > length { 0 } else { offset });
    }

    if args.from_start {
        if length > LARGE_FILE_BYTES {
            eprintln!(
                "raqeebah: --from-start will send all {} MiB of {} as new events, \
                 stamped with the time they are read rather than written.",
                length / (1024 * 1024),
                args.file.display()
            );
        }
        return Ok(0);
    }

    Ok(length)
}

/// Holds the file open across polls.
///
/// Keeping the handle is what makes a rotation lossless. Once the path has been
/// renamed it no longer names the bytes we still have to read, so a tailer that
/// reopens by path each time can never recover what was written between its last
/// poll and the rename — it loses the tail of every rotated file, quietly, every
/// time.
struct Tail {
    file: Option<File>,
    /// Read cursor in the current file.
    position: u64,
    /// The last few bytes already consumed — see `content_replaced`.
    anchor: Vec<u8>,
    splitter: Splitter,
}

/// Enough to make a coincidental match implausible, small enough that re-reading
/// it on every poll costs nothing.
const ANCHOR_BYTES: u64 = 64;

impl Tail {
    fn open(&mut self, path: &Path, at: u64) {
        let Ok(mut file) = File::open(path) else {
            return;
        };
        if file.seek(SeekFrom::Start(at)).is_err() {
            return;
        }
        self.position = at;
        self.file = Some(file);
        self.anchor.clear();
        self.refresh_anchor();
    }

    /// Re-reads the bytes immediately behind the cursor and remembers them.
    fn refresh_anchor(&mut self) {
        self.anchor.clear();
        let n = ANCHOR_BYTES.min(self.position);
        if n == 0 {
            return;
        }
        let position = self.position;
        let Some(file) = self.file.as_mut() else {
            return;
        };

        let mut buf = vec![0u8; n as usize];
        if file.seek(SeekFrom::Start(position - n)).is_ok()
            && std::io::Read::read_exact(file, &mut buf).is_ok()
        {
            self.anchor = buf;
        }
        let _ = file.seek(SeekFrom::Start(position));
    }

    /// Whether the bytes we already read have changed underneath us.
    ///
    /// This catches the case file length cannot: `logrotate --copytruncate`
    /// empties the file in place and the application immediately writes past
    /// where we had read to, so between two polls the file is the same inode and
    /// *longer* than our cursor. Judged on length alone that is an append, and
    /// reading on from the old cursor slices into the middle of a new line —
    /// emitting a mangled fragment rather than the line that was written.
    ///
    /// Comparing a few bytes behind the cursor costs one short read per poll and
    /// settles it.
    fn content_replaced(&mut self) -> bool {
        if self.anchor.is_empty() {
            return false;
        }
        let position = self.position;
        let n = self.anchor.len();
        let Some(file) = self.file.as_mut() else {
            return false;
        };

        let mut buf = vec![0u8; n];
        let read = file.seek(SeekFrom::Start(position - n as u64)).is_ok()
            && std::io::Read::read_exact(file, &mut buf).is_ok();
        let _ = file.seek(SeekFrom::Start(position));

        read && buf != self.anchor
    }

    /// The offset worth persisting: the start of the incomplete line, not the
    /// read cursor past it. A restart must re-read a half-written line rather
    /// than send its two halves as separate records.
    fn durable_offset(&self) -> u64 {
        self.position.saturating_sub(self.splitter.pending() as u64)
    }

    /// Reads to the end of the held handle, emitting complete lines.
    fn drain(&mut self, run_id: &str, sequence: &AtomicU64, buffer: &Arc<Mutex<Buffer>>) -> u64 {
        let Some(file) = self.file.as_mut() else {
            return 0;
        };

        let mut chunk = [0u8; 64 * 1024];
        let mut lines = 0;

        loop {
            let n = match file.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };

            self.position += n as u64;

            for line in self.splitter.feed(&chunk[..n]) {
                enqueue(buffer, event::from_line(run_id, next(sequence), line));
                lines += 1;
            }
        }

        self.refresh_anchor();
        lines
    }

    /// Ends the current generation, shipping any unterminated trailing line.
    ///
    /// A file that was rotated or truncated will never gain that newline, so
    /// holding the fragment back would silently drop the last line of every
    /// rotated file.
    fn close_generation(
        &mut self,
        run_id: &str,
        sequence: &AtomicU64,
        buffer: &Arc<Mutex<Buffer>>,
    ) -> u64 {
        self.file = None;
        match self.splitter.finish() {
            Some(line) => {
                enqueue(buffer, event::from_line(run_id, next(sequence), line));
                1
            }
            None => 0,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn follow(
    args: &Watch,
    start: u64,
    state_key: &str,
    run_id: &str,
    sequence: &AtomicU64,
    buffer: &Arc<Mutex<Buffer>>,
    interrupted: &std::sync::atomic::AtomicBool,
) -> u64 {
    let interval = Duration::from_millis(args.interval.max(1));
    let mut tail = Tail {
        file: None,
        position: start,
        anchor: Vec::new(),
        splitter: Splitter::new(args.max_line_bytes),
    };
    let mut previous_id: Option<FileId> = None;
    let mut lines = 0u64;

    while !interrupted.load(Ordering::SeqCst) {
        let current = stat(&args.file);
        let mut action = transition(previous_id, tail.position, current);

        // Length said "appended", but the bytes behind the cursor say the file
        // was replaced. Trust the bytes.
        if matches!(action, Action::ReadOn | Action::Idle) && tail.content_replaced() {
            action = Action::Restart;
        }

        match action {
            Action::Wait | Action::Idle => {}

            Action::ReadOn => {
                if tail.file.is_none() {
                    tail.open(&args.file, tail.position);
                }
                lines += tail.drain(run_id, sequence, buffer);
            }

            Action::Restart => {
                // Same file, replaced in place. Whatever we were mid-way
                // through is gone, so close it out before starting again.
                lines += tail.close_generation(run_id, sequence, buffer);
                tail.open(&args.file, 0);
                lines += tail.drain(run_id, sequence, buffer);
            }

            Action::Rotated => {
                // Drain the handle we are still holding first — it is the old
                // file, and it holds everything written between the last poll
                // and the rename.
                lines += tail.drain(run_id, sequence, buffer);
                lines += tail.close_generation(run_id, sequence, buffer);
                tail.open(&args.file, 0);
                lines += tail.drain(run_id, sequence, buffer);
            }
        }

        // Only update once the file has actually been seen. A missing file
        // during a rotation window must not be remembered as the new identity,
        // or the file that replaces it looks unchanged.
        if let Some((id, _)) = current {
            previous_id = Some(id);
        }

        if let Ok(buffer) = buffer.lock() {
            let _ = buffer.set_meta(state_key, &tail.durable_offset().to_string());
        }

        std::thread::sleep(interval);
    }

    lines + tail.close_generation(run_id, sequence, buffer)
}

#[cfg(unix)]
fn stat(path: &Path) -> Option<(FileId, u64)> {
    use std::os::unix::fs::MetadataExt;
    let metadata = std::fs::metadata(path).ok()?;
    Some((
        FileId(((metadata.dev() as u128) << 64) | metadata.ino() as u128),
        metadata.len(),
    ))
}

#[cfg(windows)]
fn stat(path: &Path) -> Option<(FileId, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };

    let file = std::fs::File::open(path).ok()?;
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };

    // SAFETY: the handle comes from a File held open across the call, so it is
    // valid, and `info` is a correctly sized struct the call may write to.
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, &mut info) };
    if ok == 0 {
        return None;
    }

    let serial = info.dwVolumeSerialNumber as u128;
    let index = ((info.nFileIndexHigh as u128) << 32) | info.nFileIndexLow as u128;
    let len = ((info.nFileSizeHigh as u64) << 32) | info.nFileSizeLow as u64;

    Some((FileId((serial << 64) | index), len))
}

#[cfg(not(any(unix, windows)))]
fn stat(path: &Path) -> Option<(FileId, u64)> {
    // Without a stable file identity, a rotation cannot be detected and is read
    // as a truncation instead — the content is still captured.
    let metadata = std::fs::metadata(path).ok()?;
    Some((FileId(0), metadata.len()))
}

fn next(sequence: &AtomicU64) -> u64 {
    sequence.fetch_add(1, Ordering::SeqCst)
}

fn enqueue(buffer: &Arc<Mutex<Buffer>>, event: Event) {
    let Ok(buffer) = buffer.lock() else {
        return;
    };
    if let Err(e) = buffer.enqueue(&event) {
        eprintln!("raqeebah: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: FileId = FileId(1);
    const B: FileId = FileId(2);

    #[test]
    fn a_file_that_grew_is_read_on_from_the_cursor() {
        assert_eq!(transition(Some(A), 100, Some((A, 250))), Action::ReadOn);
    }

    #[test]
    fn a_file_at_the_same_length_is_idle() {
        assert_eq!(transition(Some(A), 100, Some((A, 100))), Action::Idle);
    }

    /// `> file` and logrotate's copytruncate both shorten the file in place.
    /// Reading on from the old cursor would skip everything written since.
    #[test]
    fn a_truncated_file_restarts_from_the_beginning() {
        assert_eq!(transition(Some(A), 500, Some((A, 20))), Action::Restart);
        assert_eq!(transition(Some(A), 500, Some((A, 0))), Action::Restart);
    }

    /// A rotation keeps the path and changes the inode. Detecting it by size
    /// alone would miss a new file that happens to be longer.
    #[test]
    fn a_replaced_file_is_a_rotation_whatever_its_size() {
        assert_eq!(transition(Some(A), 500, Some((B, 10))), Action::Rotated);
        assert_eq!(transition(Some(A), 500, Some((B, 900))), Action::Rotated);
    }

    /// The gap between `mv` and the next `create` is ordinary operation, not a
    /// failure — a watcher that exited there would die on every rotation.
    #[test]
    fn a_missing_file_is_waited_for() {
        assert_eq!(transition(Some(A), 500, None), Action::Wait);
        assert_eq!(transition(None, 0, None), Action::Wait);
    }

    #[test]
    fn the_first_poll_reads_from_wherever_it_was_told_to_start() {
        assert_eq!(transition(None, 0, Some((A, 900))), Action::ReadOn);
        assert_eq!(transition(None, 900, Some((A, 900))), Action::ReadOn);
    }

    /// The persisted offset must point at the start of an incomplete line, not
    /// past it. Persisting the read cursor would lose the first half of a line
    /// that was being written when the watcher stopped.
    #[test]
    fn the_durable_offset_excludes_a_half_written_line() {
        let mut tail = Tail {
            file: None,
            position: 0,
            anchor: Vec::new(),
            splitter: Splitter::new(crate::lines::MAX_LINE_BYTES),
        };

        tail.splitter.feed(b"complete\npartial");
        tail.position = 16;

        assert_eq!(tail.durable_offset(), 9); // "complete\n"
    }

    /// The copytruncate case, end to end over a real file.
    ///
    /// This is the one length cannot catch: same inode, and longer than the
    /// cursor, so `transition` says "appended". Reading on from the old cursor
    /// slices into the middle of a line and ships a mangled fragment — which is
    /// worse than losing it, because it looks like something the program wrote.
    #[test]
    fn a_truncate_and_refill_past_the_cursor_is_detected() {
        let path = std::env::temp_dir().join(format!(
            "raqeebah-anchor-{}-{:?}.log",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_file(&path);
        std::fs::write(&path, b"first-generation-line\n").unwrap();

        let mut tail = Tail {
            file: None,
            position: 0,
            anchor: Vec::new(),
            splitter: Splitter::new(crate::lines::MAX_LINE_BYTES),
        };
        let buffer = Arc::new(Mutex::new(Buffer::in_memory()));
        let sequence = AtomicU64::new(0);

        tail.open(&path, 0);
        assert_eq!(tail.drain("run", &sequence, &buffer), 1);
        assert_eq!(tail.position, 22);
        assert!(
            !tail.content_replaced(),
            "an untouched file must read as untouched"
        );

        // Truncate and refill past the cursor, as copytruncate does.
        std::fs::write(&path, b"second-generation-much-longer-line\n").unwrap();
        assert_eq!(
            transition(Some(A), tail.position, Some((A, 35))),
            Action::ReadOn,
            "length alone cannot see this, which is why the anchor exists"
        );
        assert!(tail.content_replaced());

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_generation_that_ends_ships_its_unterminated_tail() {
        let mut tail = Tail {
            file: None,
            position: 0,
            anchor: Vec::new(),
            splitter: Splitter::new(crate::lines::MAX_LINE_BYTES),
        };
        assert!(tail.splitter.feed(b"no newline yet").is_empty());
        assert_eq!(tail.splitter.pending(), 14);

        // The file is about to be rotated away, so that fragment will never be
        // terminated. Holding it back would drop the last line every time.
        let buffer = Arc::new(Mutex::new(Buffer::in_memory()));
        let sequence = AtomicU64::new(0);
        assert_eq!(tail.close_generation("run", &sequence, &buffer), 1);
        assert_eq!(tail.splitter.pending(), 0);
    }
}
