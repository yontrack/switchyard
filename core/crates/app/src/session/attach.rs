//! One terminal attachment: batching, acknowledgements and the lag limit (`events.md` section 4).

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use switchyard_model::{DetachReason, TerminalFrame};
use switchyard_state::ExitSummary;

use crate::events::FrameSink;
use crate::screen::ScreenModel;

/// Output is batched into one frame every 8 ms (rule 2)...
pub(crate) const BATCH_INTERVAL: Duration = Duration::from_millis(8);
/// ...or at 64 KiB, whichever comes first.
pub(crate) const BATCH_MAX_BYTES: usize = 64 * 1024;
/// Above this many unacknowledged bytes the core stops sending output (rule 5).
pub(crate) const LAG_LIMIT_BYTES: usize = 2 * 1024 * 1024;

pub(crate) struct Attachment {
    pub id: String,
    sink: Box<dyn FrameSink>,
    seq: u64,
    pending: Vec<u8>,
    /// When the pending bytes must go out.
    pub flush_at: Option<Instant>,
    unacked: VecDeque<(u64, usize)>,
    unacked_bytes: usize,
    lagging: bool,
}

pub(crate) fn b64(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

impl Attachment {
    pub fn new(id: String, sink: Box<dyn FrameSink>) -> Attachment {
        Attachment {
            id,
            sink,
            seq: 0,
            pending: Vec::new(),
            flush_at: None,
            unacked: VecDeque::new(),
            unacked_bytes: 0,
            lagging: false,
        }
    }

    /// Sends a frame built with the next per-attachment `seq`. `false`: the receiving side is
    /// gone and the attachment must be dropped.
    fn send(&mut self, build: impl FnOnce(u64) -> TerminalFrame) -> bool {
        self.seq += 1;
        self.sink.send(build(self.seq)).is_ok()
    }

    /// The first frame of every attachment, and the one that resumes after a lag.
    pub fn send_snapshot(&mut self, screen: &mut ScreenModel) -> bool {
        let (cols, rows) = screen.size();
        let data = b64(&screen.snapshot());
        self.send(|seq| TerminalFrame::Snapshot {
            seq,
            cols,
            rows,
            data,
        })
    }

    /// Queues output read after the snapshot. `false`: the sink is gone.
    pub fn push_output(&mut self, bytes: &[u8]) -> bool {
        if self.lagging {
            // The screen model keeps up; a new snapshot replaces what is dropped here.
            return true;
        }
        self.pending.extend_from_slice(bytes);
        if self.pending.len() >= BATCH_MAX_BYTES {
            return self.flush();
        }
        if self.flush_at.is_none() && !self.pending.is_empty() {
            self.flush_at = Some(Instant::now() + BATCH_INTERVAL);
        }
        true
    }

    /// Sends the pending output now, in frames of at most 64 KiB.
    pub fn flush(&mut self) -> bool {
        self.flush_at = None;
        while !self.pending.is_empty() {
            let take = self.pending.len().min(BATCH_MAX_BYTES);
            let chunk: Vec<u8> = self.pending.drain(..take).collect();
            let data = b64(&chunk);
            let mut sent_seq = 0;
            let ok = self.send(|seq| {
                sent_seq = seq;
                TerminalFrame::Output { seq, data }
            });
            if !ok {
                return false;
            }
            self.unacked.push_back((sent_seq, chunk.len()));
            self.unacked_bytes += chunk.len();
            if self.unacked_bytes > LAG_LIMIT_BYTES {
                self.lagging = true;
                self.pending.clear();
                break;
            }
        }
        true
    }

    /// `terminal_ack`: the view has written every frame up to `seq`. When the core had stopped
    /// sending and everything sent is now acknowledged, it sends a fresh snapshot and resumes.
    pub fn ack(&mut self, seq: u64, screen: &mut ScreenModel) -> bool {
        while let Some((s, bytes)) = self.unacked.front().copied() {
            if s > seq {
                break;
            }
            self.unacked.pop_front();
            self.unacked_bytes = self.unacked_bytes.saturating_sub(bytes);
        }
        if self.lagging && self.unacked.is_empty() {
            self.lagging = false;
            self.pending.clear();
            self.flush_at = None;
            return self.send_snapshot(screen);
        }
        true
    }

    pub fn send_resized(&mut self, cols: u16, rows: u16) -> bool {
        self.send(|seq| TerminalFrame::Resized { seq, cols, rows })
    }

    pub fn send_exited(&mut self, exit: ExitSummary) -> bool {
        self.send(|seq| TerminalFrame::Exited { seq, exit })
    }

    pub fn send_detached(&mut self, reason: DetachReason) -> bool {
        self.send(|seq| TerminalFrame::Detached { seq, reason })
    }

    /// The core stopped sending output because the view is more than 2 MiB behind.
    pub fn is_lagging(&self) -> bool {
        self.lagging
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::events::FrameSinkClosed;

    struct Recorder(Arc<Mutex<Vec<TerminalFrame>>>);
    impl FrameSink for Recorder {
        fn send(&self, frame: TerminalFrame) -> Result<(), FrameSinkClosed> {
            self.0.lock().unwrap().push(frame);
            Ok(())
        }
    }

    fn setup() -> (Attachment, Arc<Mutex<Vec<TerminalFrame>>>, ScreenModel) {
        let frames = Arc::new(Mutex::new(Vec::new()));
        let attachment = Attachment::new("a".into(), Box::new(Recorder(frames.clone())));
        (attachment, frames, ScreenModel::new(80, 24))
    }

    #[test]
    fn snapshot_first_then_output_with_strictly_increasing_seq() {
        let (mut a, frames, mut screen) = setup();
        assert!(a.send_snapshot(&mut screen));
        assert!(a.push_output(b"abc"));
        assert!(a.flush_at.is_some());
        assert!(a.flush());
        let frames = frames.lock().unwrap();
        assert!(matches!(
            frames[0],
            TerminalFrame::Snapshot {
                seq: 1,
                cols: 80,
                rows: 24,
                ..
            }
        ));
        assert!(matches!(frames[1], TerminalFrame::Output { seq: 2, .. }));
    }

    #[test]
    fn a_batch_at_64_kib_is_sent_at_once() {
        let (mut a, frames, mut screen) = setup();
        a.send_snapshot(&mut screen);
        a.push_output(&vec![b'x'; BATCH_MAX_BYTES + 10]);
        let count = frames.lock().unwrap().len();
        // Snapshot, a full 64 KiB frame, then the 10 leftover bytes.
        assert_eq!(count, 3);
        assert!(a.flush_at.is_none());
    }

    #[test]
    fn lag_stops_output_until_everything_is_acknowledged_then_snapshots() {
        let (mut a, frames, mut screen) = setup();
        a.send_snapshot(&mut screen);
        // 33 frames of 64 KiB: 2 MiB + 64 KiB unacknowledged.
        for _ in 0..33 {
            a.push_output(&vec![b'x'; BATCH_MAX_BYTES]);
        }
        assert!(a.is_lagging());
        let sent = frames.lock().unwrap().len();
        a.push_output(b"dropped while lagging");
        assert_eq!(frames.lock().unwrap().len(), sent);
        // A partial acknowledgement does not resume.
        a.ack(5, &mut screen);
        assert!(a.is_lagging());
        // Acknowledging everything sent sends a snapshot and resumes.
        a.ack(u64::MAX, &mut screen);
        assert!(!a.is_lagging());
        let frames = frames.lock().unwrap();
        assert!(matches!(
            frames.last().unwrap(),
            TerminalFrame::Snapshot { .. }
        ));
    }

    #[test]
    fn a_closed_sink_is_reported() {
        struct Closed;
        impl FrameSink for Closed {
            fn send(&self, _: TerminalFrame) -> Result<(), FrameSinkClosed> {
                Err(FrameSinkClosed)
            }
        }
        let mut a = Attachment::new("a".into(), Box::new(Closed));
        let mut screen = ScreenModel::new(80, 24);
        assert!(!a.send_snapshot(&mut screen));
    }
}
