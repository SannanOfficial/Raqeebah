/// The default fragment bound.
///
/// This is a memory bound, not a formatting rule. A program that emits a
/// gigabyte without a newline would otherwise grow this buffer until the
/// wrapper dies — taking the child's monitoring with it, and for a reason that
/// has nothing to do with the child.
pub const MAX_LINE_BYTES: usize = 64 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    /// The bytes were not valid UTF-8 and were replaced. The event column is
    /// `TEXT`, so there is no lossless option — but a reader comparing this
    /// against the original file deserves to know why they differ.
    pub lossy: bool,
    /// Emitted because the fragment bound was reached, not because a newline
    /// arrived. The next line is a continuation of this one.
    pub split: bool,
    /// The stream ended without a final newline.
    pub unterminated: bool,
}

impl Line {
    fn plain(text: String, lossy: bool) -> Self {
        Line {
            text,
            lossy,
            split: false,
            unterminated: false,
        }
    }
}

/// Splits a byte stream into lines, and does nothing else.
///
/// Deliberately dumb. It does not join stack traces, attach indented
/// continuations to the line above, or recognise any log format. Framing is the
/// sender's business: a program that prints a Java trace as forty lines meant
/// forty lines, and a wrapper that guesses otherwise is editing the record
/// before it enters an append-only chain.
pub struct Splitter {
    buf: Vec<u8>,
    max_line: usize,
}

impl Splitter {
    pub fn new(max_line: usize) -> Self {
        Splitter {
            buf: Vec::new(),
            // A zero bound would emit an unbounded stream of empty fragments.
            max_line: max_line.max(1),
        }
    }

    /// Feeds bytes in, yielding every line completed by them.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Line> {
        let mut out = Vec::new();

        for &byte in bytes {
            if byte == b'\n' {
                let raw = std::mem::take(&mut self.buf);
                out.push(decode(strip_cr(&raw)));
                continue;
            }

            self.buf.push(byte);

            if self.buf.len() >= self.max_line {
                let raw = std::mem::take(&mut self.buf);
                let mut line = decode(&raw);
                line.split = true;
                out.push(line);
            }
        }

        out
    }

    /// Bytes held back because no newline has arrived yet.
    ///
    /// A file tailer needs this to persist an offset that points at the start
    /// of the incomplete line rather than past it, so a restart re-reads the
    /// line instead of losing its first half.
    pub fn pending(&self) -> usize {
        self.buf.len()
    }

    /// Flushes whatever is left when the stream ends.
    ///
    /// A trailing fragment with no newline is real output and must be shipped;
    /// the flag says the process did not terminate it, so nobody reads the
    /// absence of a newline as a truncated capture.
    pub fn finish(&mut self) -> Option<Line> {
        if self.buf.is_empty() {
            return None;
        }
        let raw = std::mem::take(&mut self.buf);
        let mut line = decode(strip_cr(&raw));
        line.unterminated = true;
        Some(line)
    }
}

/// Strips one carriage return before a newline, and only one.
///
/// CRLF is a line ending; a run of them is content, and a reader diffing
/// against the source file would notice them missing.
fn strip_cr(raw: &[u8]) -> &[u8] {
    match raw.split_last() {
        Some((b'\r', rest)) => rest,
        _ => raw,
    }
}

fn decode(raw: &[u8]) -> Line {
    match String::from_utf8_lossy(raw) {
        std::borrow::Cow::Borrowed(s) => Line::plain(s.to_string(), false),
        std::borrow::Cow::Owned(s) => Line::plain(s, true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(lines: &[Line]) -> Vec<&str> {
        lines.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn splits_on_newlines_and_keeps_the_tail() {
        let mut s = Splitter::new(MAX_LINE_BYTES);
        let out = s.feed(b"one\ntwo\nthree");
        assert_eq!(texts(&out), ["one", "two"]);
        assert_eq!(s.finish().unwrap().text, "three");
    }

    #[test]
    fn a_trailing_newline_leaves_nothing_to_flush() {
        let mut s = Splitter::new(MAX_LINE_BYTES);
        assert_eq!(texts(&s.feed(b"one\n")), ["one"]);
        assert!(s.finish().is_none());
    }

    #[test]
    fn crlf_is_a_line_ending_but_a_lone_cr_is_content() {
        let mut s = Splitter::new(MAX_LINE_BYTES);
        let out = s.feed(b"one\r\ntwo\r\r\n");
        assert_eq!(texts(&out), ["one", "two\r"]);
    }

    /// A blank line in a log is information — a paragraph break in a stack
    /// trace, a separator a script printed on purpose. Dropping empties would
    /// silently reflow the output.
    #[test]
    fn empty_lines_survive() {
        let mut s = Splitter::new(MAX_LINE_BYTES);
        assert_eq!(texts(&s.feed(b"a\n\n\nb\n")), ["a", "", "", "b"]);
    }

    /// The tail must survive across reads. A pipe hands over whatever happened
    /// to be in the kernel buffer, so a line arriving in three pieces is the
    /// ordinary case, not an edge one.
    #[test]
    fn a_line_split_across_feeds_is_reassembled() {
        let mut s = Splitter::new(MAX_LINE_BYTES);
        assert!(s.feed(b"hel").is_empty());
        assert!(s.feed(b"lo wor").is_empty());
        assert_eq!(texts(&s.feed(b"ld\n")), ["hello world"]);
    }

    #[test]
    fn an_overlong_line_is_emitted_in_flagged_fragments() {
        let mut s = Splitter::new(4);
        let out = s.feed(b"abcdefgh\n");
        assert_eq!(texts(&out), ["abcd", "efgh", ""]);
        assert!(out[0].split);
        assert!(out[1].split);
        // The newline arrived with the buffer already flushed, so the third is
        // a genuine empty line rather than a fragment.
        assert!(!out[2].split);
    }

    #[test]
    fn invalid_utf8_is_replaced_and_flagged() {
        let mut s = Splitter::new(MAX_LINE_BYTES);
        let out = s.feed(b"caf\xff\n");
        assert!(out[0].lossy);
        assert!(out[0].text.contains('\u{fffd}'));

        let mut s = Splitter::new(MAX_LINE_BYTES);
        assert!(!s.feed("café\n".as_bytes())[0].lossy);
    }

    #[test]
    fn an_unterminated_tail_is_flagged() {
        let mut s = Splitter::new(MAX_LINE_BYTES);
        s.feed(b"no newline here");
        let line = s.finish().unwrap();
        assert!(line.unterminated);
        assert_eq!(line.text, "no newline here");
    }
}
