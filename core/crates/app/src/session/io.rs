//! The two bounded paths between a pseudo-terminal and its session task.
//!
//! **Input.** A write to the PTY master blocks when the child stops reading (a hung CLI, a
//! large paste while it is busy). It never runs on the session task: [`PtyWriter`] owns one
//! thread that writes, fed by a queue capped at [`MAX_QUEUED_INPUT`] bytes. A full queue is
//! reported to the caller ([`InputRefused::Full`]) instead of blocking or growing.
//!
//! **Output.** The reader thread hands the task chunks of terminal output. At most
//! [`MAX_OUTPUT_IN_FLIGHT`] bytes are queued for the task at once ([`OutputBudget`]); beyond
//! that the reader waits, which makes the child wait on its own write, as on any terminal.
//! Nothing is dropped, so the screen model never needs a resync.

use std::io::ErrorKind;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use switchyard_platform::pty::PtySession;

/// Bytes of keystrokes and pastes waiting for the writer thread. A single message larger than
/// this is accepted when the queue is empty, so a big paste is not impossible, only bounded.
pub(crate) const MAX_QUEUED_INPUT: usize = 1024 * 1024;
/// Bytes of terminal output queued for the session task.
pub(crate) const MAX_OUTPUT_IN_FLIGHT: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum InputRefused {
    /// The child is not reading and the queue is full.
    Full,
    /// The writer thread has ended: the process is gone.
    Closed,
}

/// The thread that writes to the PTY master. Cheap to share; the thread ends when the last
/// sender is dropped or a write fails (the child is gone).
pub(crate) struct PtyWriter {
    tx: Sender<Vec<u8>>,
    queued: Arc<AtomicUsize>,
}

impl PtyWriter {
    pub(crate) fn spawn(pty: Arc<PtySession>) -> std::io::Result<PtyWriter> {
        let (tx, rx) = channel::<Vec<u8>>();
        let queued = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&queued);
        std::thread::Builder::new()
            .name("pty-writer".into())
            .spawn(move || {
                while let Ok(bytes) = rx.recv() {
                    let result = pty.write_all(&bytes);
                    counter.fetch_sub(bytes.len(), Ordering::SeqCst);
                    // A write error means the child is gone; the exit follows on its own.
                    if result.is_err() {
                        break;
                    }
                }
                // Whatever is still queued will never be written.
                while rx.try_recv().is_ok() {}
            })?;
        Ok(PtyWriter { tx, queued })
    }

    /// Queues `bytes` for the child. Never blocks.
    pub(crate) fn enqueue(&self, bytes: Vec<u8>) -> Result<(), InputRefused> {
        if bytes.is_empty() {
            return Ok(());
        }
        let len = bytes.len();
        // Reserve first so two callers cannot both fit under the cap.
        let before = self.queued.fetch_add(len, Ordering::SeqCst);
        if before > 0 && before + len > MAX_QUEUED_INPUT {
            self.queued.fetch_sub(len, Ordering::SeqCst);
            return Err(InputRefused::Full);
        }
        if self.tx.send(bytes).is_err() {
            self.queued.fetch_sub(len, Ordering::SeqCst);
            return Err(InputRefused::Closed);
        }
        Ok(())
    }
}

/// Bytes of terminal output handed to the session task and not yet processed.
#[derive(Default)]
pub(crate) struct OutputBudget {
    in_flight: Mutex<usize>,
    freed: Condvar,
}

impl OutputBudget {
    /// Called by the reader thread before it sends a chunk. Waits while the task is behind.
    /// Returns `false` if `abandoned()` became true (the task is gone) while waiting.
    pub(crate) fn acquire(&self, len: usize, abandoned: impl Fn() -> bool) -> bool {
        let mut in_flight = self.in_flight.lock().unwrap_or_else(|p| p.into_inner());
        while *in_flight > 0 && *in_flight + len > MAX_OUTPUT_IN_FLIGHT {
            if abandoned() {
                return false;
            }
            let (next, _) = self
                .freed
                .wait_timeout(in_flight, Duration::from_millis(100))
                .unwrap_or_else(|p| p.into_inner());
            in_flight = next;
        }
        *in_flight += len;
        true
    }

    /// Called by the task when it has processed a chunk.
    pub(crate) fn release(&self, len: usize) {
        let mut in_flight = self.in_flight.lock().unwrap_or_else(|p| p.into_inner());
        *in_flight = in_flight.saturating_sub(len);
        self.freed.notify_all();
    }
}

/// Reads `reader` until the end, sending each chunk through `send` under the budget.
/// `send` returns `false` when the task is gone.
pub(crate) fn pump_output(
    mut reader: Box<dyn std::io::Read + Send>,
    budget: &OutputBudget,
    send: impl Fn(Vec<u8>) -> bool,
    task_gone: impl Fn() -> bool,
) {
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => {
                if !budget.acquire(n, &task_gone) {
                    return;
                }
                if !send(buf[..n].to_vec()) {
                    return;
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn the_output_budget_blocks_the_reader_until_the_task_catches_up() {
        let budget = Arc::new(OutputBudget::default());
        assert!(budget.acquire(MAX_OUTPUT_IN_FLIGHT, || false));
        let waiting = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let (b, w, d) = (Arc::clone(&budget), Arc::clone(&waiting), Arc::clone(&done));
        let reader = std::thread::spawn(move || {
            w.store(true, Ordering::SeqCst);
            let ok = b.acquire(1, || false);
            d.store(true, Ordering::SeqCst);
            ok
        });
        while !waiting.load(Ordering::SeqCst) {
            std::thread::yield_now();
        }
        assert!(
            !done.load(Ordering::SeqCst)
                || budget.in_flight.lock().unwrap().eq(&MAX_OUTPUT_IN_FLIGHT),
            "the reader must wait while the budget is spent"
        );
        budget.release(MAX_OUTPUT_IN_FLIGHT);
        assert!(reader.join().unwrap());
    }

    #[test]
    fn a_waiting_reader_gives_up_when_the_task_is_gone() {
        let budget = OutputBudget::default();
        assert!(budget.acquire(MAX_OUTPUT_IN_FLIGHT, || false));
        assert!(!budget.acquire(1, || true));
    }
}
