//! Keeping the computer awake while a session is working (`Settings.keepAwake`, issue #11).

use std::sync::Mutex;

use switchyard_platform::power::AwakeAssertion;
use switchyard_state::SessionState;

use crate::events::PowerControl;
use crate::inner::lock;

/// The production [`PowerControl`]: the platform's idle-sleep assertion.
#[derive(Default)]
pub struct SystemPower {
    held: Mutex<Option<AwakeAssertion>>,
}

impl PowerControl for SystemPower {
    fn keep_awake(&self, working_sessions: usize) {
        let mut held = lock(&self.held);
        if working_sessions == 0 {
            *held = None;
            return;
        }
        let reason = if working_sessions == 1 {
            "Switchyard: 1 session running".to_string()
        } else {
            format!("Switchyard: {working_sessions} sessions running")
        };
        // The new one is taken before the old one is dropped: no gap. On a refusal the old
        // one, if any, stays held.
        match AwakeAssertion::hold(&reason) {
            Ok(next) => *held = Some(next),
            Err(e) => tracing::warn!("the idle-sleep assertion was refused: {e}"),
        }
    }
}

/// [`PowerControl`] of a test-mode core: nothing is held.
pub(crate) struct NoPower;

impl PowerControl for NoPower {
    fn keep_awake(&self, _working_sessions: usize) {}
}

/// How many sessions keep the computer awake: those `starting`, `running` or `stuck` while the
/// setting is on, none while it is off. A session waiting on the user, or `stopped`, does not
/// count.
pub(crate) fn working_sessions(
    enabled: bool,
    states: impl IntoIterator<Item = SessionState>,
) -> usize {
    if !enabled {
        return 0;
    }
    states
        .into_iter()
        .filter(|s| {
            matches!(
                s,
                SessionState::Starting | SessionState::Running | SessionState::Stuck
            )
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use SessionState::*;

    const ALL: [SessionState; 9] = SessionState::ALL;

    #[test]
    fn only_starting_running_and_stuck_sessions_count() {
        assert_eq!(working_sessions(true, ALL), 3);
        assert_eq!(working_sessions(true, [Running, Running, WaitingForMe]), 2);
        assert_eq!(
            working_sessions(true, [NeedsPermission, WaitingForMe, Ended]),
            0
        );
        // Switchyard caused a stopped session's end: it never keeps the computer awake.
        assert_eq!(working_sessions(true, [Stopped, Stopped, Running]), 1);
    }

    #[test]
    fn none_count_while_the_setting_is_off() {
        assert_eq!(working_sessions(false, ALL), 0);
    }
}
