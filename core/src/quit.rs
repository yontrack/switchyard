//! The decision of the quit flow (`commands.md` section 4.1), kept free of Tauri so every case
//! is a unit test.
//!
//! Every way of ending the app reaches [`QuitGate::decide`]: the Quit menu item (Cmd-Q), the
//! window's close button, and a framework `RunEvent::ExitRequested`. The answer depends only on
//! the kind of request, the number of live sessions, and two facts the gate remembers: whether a
//! confirmed quit is stopping the sessions, and whether the app itself has asked the framework
//! to exit.

use std::sync::atomic::{AtomicBool, Ordering};

/// Where a quit request came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitRequest {
    /// The user: the Quit menu item or the window's close button.
    User,
    /// The framework's `RunEvent::ExitRequested`: `code` is `Some` when `AppHandle::exit` was
    /// called, `None` when the framework itself decided (the last window closed).
    ExitRequested { code: Option<i32> },
}

/// What to do with a quit request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitDecision {
    /// Let the app exit: exit now (menu, window) or do not prevent the framework's exit.
    Allow,
    /// Keep the app open, show its window and emit `sy:quit-requested`.
    Ask,
    /// Keep the app open and do nothing: a confirmed quit is already stopping the sessions.
    Ignore,
}

/// The gate's two remembered facts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QuitState {
    /// A confirmed `app_quit` is stopping the sessions.
    pub stopping: bool,
    /// The app has asked the framework to exit (`AppExit::exit`). Never cleared.
    pub exiting: bool,
}

/// The pure decision.
pub fn decide(request: QuitRequest, live_sessions: usize, state: QuitState) -> QuitDecision {
    // Our own exit, after the flow, must go through whatever else is true: preventing it would
    // leave the app unable to quit.
    if state.exiting && matches!(request, QuitRequest::ExitRequested { code: Some(_) }) {
        return QuitDecision::Allow;
    }
    // The dialog was answered; a second request while the sessions stop cannot bypass the stop
    // nor start a second one.
    if state.stopping {
        return QuitDecision::Ignore;
    }
    if live_sessions == 0 {
        QuitDecision::Allow
    } else {
        QuitDecision::Ask
    }
}

/// The remembered facts, shared between the window, menu and run-loop callbacks and the
/// `app_quit` command. Managed state.
#[derive(Debug, Default)]
pub struct QuitGate {
    stopping: AtomicBool,
    exiting: AtomicBool,
}

impl QuitGate {
    pub fn state(&self) -> QuitState {
        QuitState {
            stopping: self.stopping.load(Ordering::SeqCst),
            exiting: self.exiting.load(Ordering::SeqCst),
        }
    }

    pub fn decide(&self, request: QuitRequest, live_sessions: usize) -> QuitDecision {
        decide(request, live_sessions, self.state())
    }

    /// A confirmed quit starts stopping the sessions.
    pub fn begin_stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
    }

    /// The confirmed quit did not go through (its command failed): requests are asked again.
    pub fn cancel_stop(&self) {
        self.stopping.store(false, Ordering::SeqCst);
    }

    /// The app is about to call `AppHandle::exit`.
    pub fn begin_exit(&self) {
        self.exiting.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use QuitDecision::{Allow, Ask, Ignore};

    const REQUESTS: [QuitRequest; 4] = [
        QuitRequest::User,
        QuitRequest::ExitRequested { code: None },
        QuitRequest::ExitRequested { code: Some(0) },
        QuitRequest::ExitRequested {
            code: Some(i32::MAX),
        },
    ];

    fn state(stopping: bool, exiting: bool) -> QuitState {
        QuitState { stopping, exiting }
    }

    #[test]
    fn with_no_live_session_every_request_is_allowed() {
        for request in REQUESTS {
            assert_eq!(
                decide(request, 0, state(false, false)),
                Allow,
                "{request:?}"
            );
        }
    }

    #[test]
    fn with_live_sessions_every_request_asks() {
        for request in REQUESTS {
            for live in [1, 2, 50] {
                assert_eq!(
                    decide(request, live, state(false, false)),
                    Ask,
                    "{request:?}"
                );
            }
        }
    }

    #[test]
    fn our_own_exit_is_never_prevented() {
        for live in [0, 1, 7] {
            for stopping in [false, true] {
                for code in [0, 1, i32::MAX] {
                    let request = QuitRequest::ExitRequested { code: Some(code) };
                    assert_eq!(decide(request, live, state(stopping, true)), Allow);
                }
            }
        }
    }

    #[test]
    fn a_framework_exit_without_a_code_is_not_our_own_exit() {
        let request = QuitRequest::ExitRequested { code: None };
        assert_eq!(decide(request, 1, state(false, true)), Ask);
        assert_eq!(decide(request, 0, state(false, true)), Allow);
    }

    #[test]
    fn a_programmatic_exit_we_did_not_start_asks_like_a_user_request() {
        let request = QuitRequest::ExitRequested { code: Some(0) };
        assert_eq!(decide(request, 3, state(false, false)), Ask);
    }

    #[test]
    fn while_a_confirmed_quit_stops_the_sessions_requests_are_ignored() {
        for request in [QuitRequest::User, QuitRequest::ExitRequested { code: None }] {
            for live in [0, 1, 4] {
                assert_eq!(decide(request, live, state(true, false)), Ignore);
            }
        }
        // Not our own exit yet, so a programmatic one is ignored as well.
        let request = QuitRequest::ExitRequested { code: Some(0) };
        assert_eq!(decide(request, 2, state(true, false)), Ignore);
    }

    #[test]
    fn the_user_request_after_the_exit_started_follows_the_live_count() {
        // Only the framework's programmatic exit is let through; a user request after our exit
        // was issued (a mocked exit in tests) is decided as usual.
        assert_eq!(decide(QuitRequest::User, 2, state(false, true)), Ask);
        assert_eq!(decide(QuitRequest::User, 0, state(false, true)), Allow);
    }

    #[test]
    fn the_gate_remembers_its_facts() {
        let gate = QuitGate::default();
        assert_eq!(gate.state(), state(false, false));
        gate.begin_stop();
        assert_eq!(gate.decide(QuitRequest::User, 1), Ignore);
        gate.cancel_stop();
        assert_eq!(gate.decide(QuitRequest::User, 1), Ask);
        gate.begin_exit();
        assert_eq!(
            gate.decide(QuitRequest::ExitRequested { code: Some(0) }, 1),
            Allow
        );
        gate.cancel_stop();
        assert!(gate.state().exiting, "the exit is never taken back");
    }
}
