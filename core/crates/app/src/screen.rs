//! The in-memory screen model of a live session (`events.md` section 4, rules 4 and 7).
//!
//! A headless terminal emulator (`vt100`, MIT) fed with every byte the child writes. It lives
//! in memory only and keeps 5,000 lines of scrollback (requirement: no scrollback
//! persistence in version 1). It produces the `snapshot` frame of an attachment and answers
//! the terminal queries the CLI sends at start-up when no view is attached.

use std::num::NonZeroU16;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Scrollback lines kept in memory (`events.md` section 4, rule 4).
pub(crate) const SCROLLBACK_LINES: usize = 5_000;

/// A terminal query the core answers itself when no view is attached (rule 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Query {
    /// `ESC [ c` and `ESC [ 0 c`: primary device attributes.
    DeviceAttributes,
    /// `ESC [ 6 n`: cursor position report.
    CursorPosition,
}

/// Finds the queries in a byte stream, across chunk boundaries. Everything else, including
/// the kitty (`ESC [ ? u`) and XTVERSION (`ESC [ > 0 q`) queries, is ignored.
#[derive(Debug, Default)]
struct QueryScanner {
    state: ScanState,
    params: Vec<u8>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum ScanState {
    #[default]
    Ground,
    Escape,
    Csi,
}

impl QueryScanner {
    /// Feeds one byte; a query is returned on its final byte.
    fn push(&mut self, byte: u8) -> Option<Query> {
        match self.state {
            ScanState::Ground => {
                if byte == 0x1b {
                    self.state = ScanState::Escape;
                }
                None
            }
            ScanState::Escape => {
                self.state = match byte {
                    b'[' => {
                        self.params.clear();
                        ScanState::Csi
                    }
                    0x1b => ScanState::Escape,
                    _ => ScanState::Ground,
                };
                None
            }
            ScanState::Csi => match byte {
                // Parameter and intermediate bytes.
                0x20..=0x3f => {
                    if self.params.len() < 16 {
                        self.params.push(byte);
                    }
                    None
                }
                // Final byte.
                0x40..=0x7e => {
                    self.state = ScanState::Ground;
                    let found = match (byte, self.params.as_slice()) {
                        (b'c', b"" | b"0") => Some(Query::DeviceAttributes),
                        (b'n', b"6") => Some(Query::CursorPosition),
                        _ => None,
                    };
                    self.params.clear();
                    found
                }
                0x1b => {
                    self.state = ScanState::Escape;
                    None
                }
                // A control character inside a sequence: give up on it.
                _ => {
                    self.state = ScanState::Ground;
                    None
                }
            },
        }
    }
}

/// Runs `f`, turning a panic of the emulator into `None`. The emulator parses raw output of
/// a program we do not control, so a bug in it must degrade the terminal view, never the
/// session.
fn contained<T>(f: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(f)).ok()
}

pub(crate) struct ScreenModel {
    parser: vt100::Parser,
    scanner: QueryScanner,
    /// How many times the emulator panicked and was reset. A reset model shows what arrived
    /// since; a view attached before keeps its own screen, because it parses the raw bytes.
    resets: u32,
    #[cfg(any(test, feature = "test-clock"))]
    fail_next: bool,
}

fn nz(value: u16) -> NonZeroU16 {
    NonZeroU16::new(value.max(1)).unwrap_or(NonZeroU16::MIN)
}

impl ScreenModel {
    pub fn new(cols: u16, rows: u16) -> ScreenModel {
        ScreenModel {
            parser: vt100::Parser::new(nz(rows), nz(cols), SCROLLBACK_LINES),
            scanner: QueryScanner::default(),
            resets: 0,
            #[cfg(any(test, feature = "test-clock"))]
            fail_next: false,
        }
    }

    /// The next emulator call panics once (tests of the isolation).
    #[cfg(any(test, feature = "test-clock"))]
    pub fn fail_next_for_test(&mut self) {
        self.fail_next = true;
    }

    #[cfg(any(test, feature = "test-clock"))]
    fn injected_failure(&mut self) {
        if std::mem::take(&mut self.fail_next) {
            panic!("injected emulator panic");
        }
    }

    /// Replaces a parser that panicked, at the size it had.
    fn reset(&mut self, cols: u16, rows: u16) {
        self.resets = self.resets.saturating_add(1);
        self.parser = vt100::Parser::new(nz(rows), nz(cols), SCROLLBACK_LINES);
        self.scanner = QueryScanner::default();
        tracing::warn!(
            resets = self.resets,
            "the screen model panicked and was reset"
        );
    }

    #[cfg(test)]
    pub fn resets(&self) -> u32 {
        self.resets
    }

    /// `(cols, rows)`.
    pub fn size(&self) -> (u16, u16) {
        let (rows, cols) = self.parser.screen().size();
        (cols.get(), rows.get())
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        let done = contained(|| {
            #[cfg(any(test, feature = "test-clock"))]
            self.injected_failure();
            self.parser.set_size(nz(rows), nz(cols));
        });
        if done.is_none() {
            self.reset(cols, rows);
        }
    }

    /// Feeds the bytes of one PTY read. With `answer` set, returns the replies to write to the
    /// child for the queries found, each computed from the screen as it was right after the
    /// query (so a cursor position report is exact even when more output follows in the chunk).
    pub fn feed(&mut self, bytes: &[u8], answer: bool) -> Vec<Vec<u8>> {
        match contained(|| self.feed_inner(bytes, answer)) {
            Some(replies) => replies,
            None => {
                let (cols, rows) = self.size();
                self.reset(cols, rows);
                Vec::new()
            }
        }
    }

    fn feed_inner(&mut self, bytes: &[u8], answer: bool) -> Vec<Vec<u8>> {
        #[cfg(any(test, feature = "test-clock"))]
        self.injected_failure();
        let mut replies = Vec::new();
        let mut start = 0;
        for (i, byte) in bytes.iter().enumerate() {
            if let Some(query) = self.scanner.push(*byte) {
                self.parser.process(&bytes[start..=i]);
                start = i + 1;
                if answer {
                    replies.push(self.reply(query));
                }
            }
        }
        if start < bytes.len() {
            self.parser.process(&bytes[start..]);
        }
        replies
    }

    fn reply(&self, query: Query) -> Vec<u8> {
        match query {
            Query::DeviceAttributes => b"\x1b[?1;2c".to_vec(),
            Query::CursorPosition => {
                let (row, col) = self.parser.screen().cursor_position();
                format!("\x1b[{};{}R", u32::from(row) + 1, u32::from(col) + 1).into_bytes()
            }
        }
    }

    /// Bytes that, written into a freshly reset xterm.js of the model's size, reproduce the
    /// scrollback, the screen, the cursor, the attributes, the alternate screen and the input
    /// modes (`events.md` section 4, rule 4).
    ///
    /// Limit: while the alternate screen is active, the primary screen's scrollback is not
    /// reachable through the emulator, so a snapshot taken then carries the alternate screen
    /// only. The CLI redraws on resize, which repairs the rest.
    pub fn snapshot(&mut self) -> Vec<u8> {
        match contained(|| self.snapshot_inner()) {
            Some(bytes) => bytes,
            None => {
                let (cols, rows) = self.size();
                self.reset(cols, rows);
                self.snapshot_inner()
            }
        }
    }

    fn snapshot_inner(&mut self) -> Vec<u8> {
        #[cfg(any(test, feature = "test-clock"))]
        self.injected_failure();
        let mut out = String::new();
        let alternate = self.parser.screen().alternate_screen();
        if !alternate {
            let (rows, cols) = {
                let (r, c) = self.parser.screen().size();
                (usize::from(r.get()), c.get())
            };
            let screen = self.parser.screen_mut();
            screen.set_scrollback(usize::MAX);
            let total = screen.scrollback();
            let mut offset = total;
            while offset > 0 {
                screen.set_scrollback(offset);
                let take = offset.min(rows);
                let lines: Vec<String> = screen.rows_formatted(0, cols).take(take).collect();
                for (i, line) in lines.iter().enumerate() {
                    out.push_str(line);
                    out.push_str("\x1b[m");
                    let wrapped = u16::try_from(i).is_ok_and(|i| screen.row_wrapped(i));
                    if !wrapped {
                        out.push_str("\r\n");
                    }
                }
                offset -= take;
            }
            screen.set_scrollback(0);
            if total > 0 {
                // Push the lines still in view into the scrollback before the screen is drawn.
                for _ in 1..rows {
                    out.push_str("\r\n");
                }
            }
        } else {
            out.push_str("\x1b[?1049h");
        }
        out.push_str(&self.parser.screen().state_formatted());
        out.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replay(bytes: &[u8], cols: u16, rows: u16) -> ScreenModel {
        let mut model = ScreenModel::new(cols, rows);
        model.feed(bytes, false);
        model
    }

    #[test]
    fn snapshot_reproduces_screen_cursor_attributes_and_modes() {
        let mut a = replay(
            b"hello \x1b[31mred\x1b[m world\r\nsecond line\x1b[?2004h\x1b[?1h",
            20,
            5,
        );
        let snapshot = a.snapshot();
        let mut b = ScreenModel::new(20, 5);
        b.feed(&snapshot, false);
        let (sa, sb) = (a.parser.screen(), b.parser.screen());
        assert_eq!(sa.contents(), sb.contents());
        assert_eq!(sa.cursor_position(), sb.cursor_position());
        assert_eq!(sa.bracketed_paste(), sb.bracketed_paste());
        assert!(sb.bracketed_paste());
        assert!(sb.application_cursor());
        assert_eq!(sb.cell(0, 6).unwrap().fgcolor(), vt100::Color::Idx(1));
    }

    #[test]
    fn snapshot_reproduces_scrollback() {
        let mut text = String::new();
        for i in 0..40 {
            text.push_str(&format!("line {i}\r\n"));
        }
        let mut a = replay(text.as_bytes(), 20, 5);
        assert!(a.parser.screen().scrollback_len() >= 30);
        let snapshot = a.snapshot();
        let mut b = ScreenModel::new(20, 5);
        b.feed(&snapshot, false);
        let total_a = a.parser.screen().scrollback_len();
        let total_b = b.parser.screen().scrollback_len();
        // The replay may carry one extra blank line from the scroll-off newlines.
        assert!(
            total_b >= total_a && total_b <= total_a + 1,
            "{total_a} {total_b}"
        );
        // The first scrollback line survives.
        b.parser.screen_mut().set_scrollback(usize::MAX);
        let first = b.parser.screen().rows(0, 20).next().unwrap();
        assert_eq!(first.trim_end(), "line 0");
        b.parser.screen_mut().set_scrollback(0);
        assert_eq!(a.parser.screen().contents(), b.parser.screen().contents());
    }

    #[test]
    fn snapshot_of_the_alternate_screen_enters_it() {
        let mut a = replay(b"main\x1b[?1049halt screen", 20, 5);
        assert!(a.parser.screen().alternate_screen());
        let snapshot = a.snapshot();
        assert!(String::from_utf8_lossy(&snapshot).contains("\x1b[?1049h"));
        let mut b = ScreenModel::new(20, 5);
        b.feed(&snapshot, false);
        assert!(b.parser.screen().alternate_screen());
        assert_eq!(a.parser.screen().contents(), b.parser.screen().contents());
    }

    #[test]
    fn queries_are_answered_across_chunks_and_only_when_asked() {
        let mut model = ScreenModel::new(20, 5);
        assert!(model.feed(b"\x1b[c", false).is_empty());
        let replies = model.feed(b"ab\x1b[", true);
        assert!(replies.is_empty());
        let replies = model.feed(b"6nx\x1b[0c\x1b[?u\x1b[>0q", true);
        assert_eq!(replies.len(), 2);
        assert_eq!(replies[0], b"\x1b[1;3R".to_vec());
        assert_eq!(replies[1], b"\x1b[?1;2c".to_vec());
    }

    #[test]
    fn cursor_report_reflects_the_screen_at_the_query() {
        let mut model = ScreenModel::new(20, 5);
        let replies = model.feed(b"abc\x1b[6nXYZ", true);
        assert_eq!(replies, vec![b"\x1b[1;4R".to_vec()]);
    }

    #[test]
    fn a_panic_of_the_emulator_resets_the_model_and_the_session_goes_on() {
        let mut model = ScreenModel::new(20, 5);
        model.feed(b"before", false);
        model.fail_next_for_test();
        // The panic is contained: no replies, a fresh model, the size kept.
        assert!(model.feed(b"\x1b[6n", true).is_empty());
        assert_eq!(model.resets(), 1);
        assert_eq!(model.size(), (20, 5));
        // The next bytes are parsed normally.
        let replies = model.feed(b"ab\x1b[6n", true);
        assert_eq!(replies, vec![b"\x1b[1;3R".to_vec()]);
        // A panic while taking a snapshot also leaves a usable model.
        model.fail_next_for_test();
        let snapshot = model.snapshot();
        assert!(!snapshot.is_empty());
        assert_eq!(model.resets(), 2);
    }

    #[test]
    fn resize_changes_the_model_size() {
        let mut model = ScreenModel::new(20, 5);
        model.resize(40, 10);
        assert_eq!(model.size(), (40, 10));
    }
}
