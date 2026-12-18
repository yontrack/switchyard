//! Event and callback interfaces of the core (`commands.md` section 5, `events.md` section 3).

use std::path::{Path, PathBuf};

use serde::Serialize;
use switchyard_model::{
    CardNoticesEvent, CardRemoteControlEvent, CardStatusEvent, DataChangedEvent, FocusCardEvent,
    KeepAwakeEvent, NotificationEvent, QuitRequestedEvent, SessionExitedEvent,
    SessionMetadataEvent, ShellEvent, TerminalFrame,
};

/// One variant per event of `events.md` section 3. Serialises to exactly that event's payload.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum CoreEvent {
    CardStatus(CardStatusEvent),
    CardNotices(CardNoticesEvent),
    CardRemoteControl(CardRemoteControlEvent),
    SessionMetadata(SessionMetadataEvent),
    SessionExited(SessionExitedEvent),
    Notification(NotificationEvent),
    DataChanged(DataChangedEvent),
    QuitRequested(QuitRequestedEvent),
    FocusCard(FocusCardEvent),
    KeepAwake(KeepAwakeEvent),
    Shell(ShellEvent),
}

impl CoreEvent {
    /// The `sy:` event name.
    pub fn name(&self) -> &'static str {
        match self {
            CoreEvent::CardStatus(_) => "sy:card-status",
            CoreEvent::CardNotices(_) => "sy:card-notices",
            CoreEvent::CardRemoteControl(_) => "sy:card-remote-control",
            CoreEvent::SessionMetadata(_) => "sy:session-metadata",
            CoreEvent::SessionExited(_) => "sy:session-exited",
            CoreEvent::Notification(_) => "sy:notification",
            CoreEvent::DataChanged(_) => "sy:data-changed",
            CoreEvent::QuitRequested(_) => "sy:quit-requested",
            CoreEvent::FocusCard(_) => "sy:focus-card",
            CoreEvent::KeepAwake(_) => "sy:keep-awake",
            CoreEvent::Shell(_) => "sy:shell",
        }
    }
}

pub trait EventSink: Send + Sync + 'static {
    /// Called by the core's single emitter task, in `seq` order.
    fn emit(&self, event: CoreEvent);
}

/// The receiving side of a frame sink is gone; the session keeps running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSinkClosed;

pub trait FrameSink: Send + 'static {
    fn send(&self, frame: TerminalFrame) -> Result<(), FrameSinkClosed>;
}

pub trait SystemNotifier: Send + Sync + 'static {
    /// `false` if the OS refused.
    fn show(&self, title: &str, body: &str) -> bool;
}

/// Keeps the computer awake (`Settings.keepAwake`, issue #11). Called only when the count
/// changes, never with the hub lock held.
pub trait PowerControl: Send + Sync + 'static {
    /// `working_sessions > 0`: hold an idle-sleep assertion naming that count (replacing any
    /// held one); `0`: release it.
    fn keep_awake(&self, working_sessions: usize);
}

pub trait Dialogs: Send + Sync + 'static {
    fn pick_directory(&self, title: Option<&str>) -> Option<PathBuf>;
    /// `dialog_pick_files` (`commands.md` section 4.1): several files allowed; empty when
    /// cancelled.
    fn pick_files(&self, title: Option<&str>) -> Vec<PathBuf>;
    /// `card_issue_open` (`commands.md` section 4.12): opens `url` in the default browser.
    /// `false` if it could not be opened (the command then returns `internal`).
    fn open_url(&self, url: &str) -> bool;
    /// `settings_update` (`commands.md` section 4.11): whether the terminal application `app`
    /// (a name or a bundle ID) is installed. Nothing is launched.
    fn app_exists(&self, app: &str) -> bool;
    /// `card_open_terminal` (`commands.md` section 4.9): opens the existing directory `dir` in
    /// the terminal application `app`. `false` if it could not be opened (`openFailed`).
    fn open_in_terminal(&self, app: &str, dir: &Path) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;
    use switchyard_model::QuitRequestedEvent;

    #[test]
    fn event_names_and_untagged_payload() {
        let e = CoreEvent::QuitRequested(QuitRequestedEvent {
            seq: 1,
            live_session_count: 0,
            card_ids: vec![],
            busy_shell_card_ids: vec![],
        });
        assert_eq!(e.name(), "sy:quit-requested");
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["liveSessionCount"], 0);
        assert!(v.get("quitRequested").is_none());
    }
}
