//! The doubles the harness hands to `AppCore`: a collecting event sink, a notification recorder,
//! scripted dialogs and a frame sink that keeps what a terminal view would have received.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use switchyard_app::{CoreEvent, Dialogs, EventSink, FrameSink, FrameSinkClosed, SystemNotifier};
use switchyard_model::{NotificationKind, TerminalFrame};
use tokio::sync::Notify;

/// Collects every event the core emits, in emission order, and wakes waiters.
#[derive(Default)]
pub struct Collector {
    events: Mutex<Vec<CoreEvent>>,
    changed: Notify,
}

impl EventSink for Collector {
    fn emit(&self, event: CoreEvent) {
        lock(&self.events).push(event);
        self.changed.notify_waiters();
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Collector {
    pub fn all(&self) -> Vec<CoreEvent> {
        lock(&self.events).clone()
    }

    pub fn len(&self) -> usize {
        lock(&self.events).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Waits for a change of the collected events (or the timeout, so a caller that also polls
    /// something that is not an event is never stuck). Returns after at most `max`.
    pub async fn changed_or(&self, max: Duration) {
        let notified = self.changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let _ = tokio::time::timeout(max, notified).await;
    }

    /// Notification kinds emitted for `card_id` from event index `from` on, with their index.
    pub fn notifications(&self, card_id: &str, from: usize) -> Vec<(usize, NotificationKind)> {
        lock(&self.events)
            .iter()
            .enumerate()
            .skip(from)
            .filter_map(|(i, e)| match e {
                CoreEvent::Notification(n) if n.card_id == card_id => Some((i, n.kind)),
                _ => None,
            })
            .collect()
    }

    /// Number of `sy:session-exited` events for `card_id`.
    pub fn exits(&self, card_id: &str) -> usize {
        lock(&self.events)
            .iter()
            .filter(|e| matches!(e, CoreEvent::SessionExited(x) if x.card_id == card_id))
            .count()
    }

    /// The `seq` of every event that carries one, in emission order.
    pub fn seqs(&self) -> Vec<u64> {
        lock(&self.events)
            .iter()
            .map(|e| match e {
                CoreEvent::CardStatus(x) => x.seq,
                CoreEvent::CardNotices(x) => x.seq,
                CoreEvent::CardRemoteControl(x) => x.seq,
                CoreEvent::SessionMetadata(x) => x.seq,
                CoreEvent::SessionExited(x) => x.seq,
                CoreEvent::Notification(x) => x.seq,
                CoreEvent::DataChanged(x) => x.seq,
                CoreEvent::QuitRequested(x) => x.seq,
                CoreEvent::FocusCard(x) => x.seq,
                CoreEvent::KeepAwake(x) => x.seq,
                CoreEvent::Shell(x) => x.seq,
            })
            .collect()
    }

    /// The last `n` events as short, content-free labels: the event name, and for a status
    /// event the states it moved between. Never a prompt, a title or terminal bytes.
    pub fn tail(&self, n: usize) -> Vec<String> {
        let events = lock(&self.events);
        let skip = events.len().saturating_sub(n);
        events.iter().skip(skip).map(label).collect()
    }
}

fn label(event: &CoreEvent) -> String {
    match event {
        CoreEvent::CardStatus(s) => format!(
            "card-status {:?}->{:?} ({:?})",
            s.previous_state, s.status.state, s.cause.event
        ),
        CoreEvent::Notification(n) => format!("notification {:?}", n.kind),
        CoreEvent::SessionExited(x) => format!("session-exited {:?}", x.outcome),
        other => other.name().to_owned(),
    }
}

/// Records every system notification (title only is kept: the body may carry a card title).
#[derive(Default)]
pub struct Recorder {
    shown: Mutex<Vec<String>>,
}

impl Recorder {
    pub fn titles(&self) -> Vec<String> {
        lock(&self.shown).clone()
    }
}

impl SystemNotifier for Recorder {
    fn show(&self, title: &str, _body: &str) -> bool {
        lock(&self.shown).push(title.to_owned());
        true
    }
}

/// Dialogs with a scripted answer. No URL is ever opened.
pub struct ScriptedDialogs(pub Option<PathBuf>);

impl Dialogs for ScriptedDialogs {
    fn pick_directory(&self, _: Option<&str>) -> Option<PathBuf> {
        self.0.clone()
    }
    fn pick_files(&self, _: Option<&str>) -> Vec<PathBuf> {
        self.0.clone().into_iter().collect()
    }
    fn open_url(&self, _: &str) -> bool {
        false
    }
    fn app_exists(&self, _: &str) -> bool {
        false
    }
    fn open_in_terminal(&self, _: &str, _: &std::path::Path) -> bool {
        false
    }
}

/// A terminal view's frame sink: keeps the frames it received, and can be closed.
#[derive(Clone, Default)]
pub struct Frames {
    inner: std::sync::Arc<Mutex<FramesInner>>,
}

#[derive(Default)]
struct FramesInner {
    frames: Vec<TerminalFrame>,
    closed: bool,
}

impl Frames {
    pub fn count(&self) -> usize {
        lock(&self.inner).frames.len()
    }

    pub fn frames(&self) -> Vec<TerminalFrame> {
        lock(&self.inner).frames.clone()
    }

    /// Whether the view has been shown anything printable: an `output` frame with bytes, or a
    /// snapshot whose screen holds a printable character (escape sequences do not count). The
    /// content itself is never kept or printed.
    pub fn has_output(&self) -> bool {
        use base64::Engine as _;
        lock(&self.inner).frames.iter().any(|f| match f {
            TerminalFrame::Output { data, .. } => !data.is_empty(),
            TerminalFrame::Snapshot { data, .. } => base64::engine::general_purpose::STANDARD
                .decode(data)
                .is_ok_and(|bytes| has_printable(&bytes)),
            _ => false,
        })
    }

    /// The receiving side goes away: the next `send` fails, as when the webview drops its channel.
    pub fn close(&self) {
        lock(&self.inner).closed = true;
    }
}

impl FrameSink for Frames {
    fn send(&self, frame: TerminalFrame) -> Result<(), FrameSinkClosed> {
        let mut inner = lock(&self.inner);
        if inner.closed {
            return Err(FrameSinkClosed);
        }
        inner.frames.push(frame);
        Ok(())
    }
}

/// A printable ASCII byte outside CSI and OSC escape sequences.
fn has_printable(bytes: &[u8]) -> bool {
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            0x1b => {
                i += 1;
                match bytes.get(i) {
                    Some(b'[') => {
                        i += 1;
                        while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                            i += 1;
                        }
                    }
                    Some(b']') => {
                        while i < bytes.len() && bytes[i] != 0x07 {
                            i += 1;
                        }
                    }
                    _ => {}
                }
            }
            0x21..=0x7e => return true,
            _ => {}
        }
        i += 1;
    }
    false
}
