//! The terminal `ActivityDetector` (`adapter.md` section 7.1).
//!
//! Pure and clockless: every method takes the AppCore clock reading `at` of the event it
//! reports. It emits edges only; the state machine keeps the current level (rule B2).

use switchyard_state::EpochMs;

/// Output more than this long after the last keystroke is the program working, not an echo.
pub const ECHO_GRACE_MS: i64 = 300;
/// Busy ends after this long without output.
pub const QUIET_MS: i64 = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityEdge {
    Busy,
    Quiet,
}

#[derive(Debug, Clone, Default)]
pub struct ActivityDetector {
    busy: bool,
    last_input_at: Option<EpochMs>,
    last_output_at: Option<EpochMs>,
}

impl ActivityDetector {
    pub fn new() -> Self {
        Self::default()
    }

    /// The detector's own level, which the machine mirrors.
    pub fn is_busy(&self) -> bool {
        self.busy
    }

    /// Terminal output of `len` bytes. Returns the busy edge if this output starts one.
    pub fn on_output(&mut self, len: usize, at: EpochMs) -> Option<ActivityEdge> {
        if len == 0 {
            return None;
        }
        if self.busy {
            self.last_output_at = Some(at);
            return None;
        }
        let echo = self
            .last_input_at
            .is_some_and(|input| at - input <= ECHO_GRACE_MS);
        if echo {
            return None;
        }
        self.busy = true;
        self.last_output_at = Some(at);
        Some(ActivityEdge::Busy)
    }

    /// The user typed into the terminal.
    pub fn on_input(&mut self, at: EpochMs) {
        self.last_input_at = Some(at);
    }

    /// Call periodically. Returns the quiet edge once `QUIET_MS` passed without output.
    pub fn poll(&mut self, at: EpochMs) -> Option<ActivityEdge> {
        if !self.busy {
            return None;
        }
        let last = self.last_output_at?;
        if at - last >= QUIET_MS {
            self.busy = false;
            Some(ActivityEdge::Quiet)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_after_idle_starts_busy_and_quiet_follows_two_seconds_of_silence() {
        let mut d = ActivityDetector::new();
        assert_eq!(d.poll(10_000), None, "idle emits nothing");
        assert_eq!(d.on_output(100, 1_000), Some(ActivityEdge::Busy));
        assert!(d.is_busy());
        assert_eq!(d.on_output(100, 1_500), None, "still busy: no second edge");
        assert_eq!(d.poll(3_499), None);
        assert_eq!(d.poll(3_500), Some(ActivityEdge::Quiet));
        assert!(!d.is_busy());
        assert_eq!(d.poll(9_000), None, "edges only");
    }

    #[test]
    fn echo_of_typing_is_not_activity() {
        let mut d = ActivityDetector::new();
        d.on_input(1_000);
        assert_eq!(d.on_output(1, 1_050), None);
        assert_eq!(d.on_output(1, 1_300), None, "exactly at the grace limit");
        assert!(!d.is_busy());
        assert_eq!(d.on_output(1, 1_301), Some(ActivityEdge::Busy));
    }

    #[test]
    fn typing_while_busy_does_not_end_busy_and_output_keeps_it_alive() {
        let mut d = ActivityDetector::new();
        assert_eq!(d.on_output(5, 0), Some(ActivityEdge::Busy));
        d.on_input(1_000);
        assert_eq!(d.on_output(5, 1_100), None);
        assert_eq!(
            d.poll(3_000),
            None,
            "output at 1100 keeps it busy until 3100"
        );
        assert_eq!(d.poll(3_100), Some(ActivityEdge::Quiet));
    }

    #[test]
    fn empty_output_is_ignored_and_a_fresh_burst_after_quiet_is_a_new_edge() {
        let mut d = ActivityDetector::new();
        assert_eq!(d.on_output(0, 5), None);
        assert_eq!(d.on_output(3, 10), Some(ActivityEdge::Busy));
        assert_eq!(d.poll(2_010), Some(ActivityEdge::Quiet));
        assert_eq!(d.on_output(3, 2_500), Some(ActivityEdge::Busy));
    }

    #[test]
    fn a_late_poll_reports_quiet_once() {
        let mut d = ActivityDetector::new();
        d.on_output(1, 0);
        assert_eq!(d.poll(60_000), Some(ActivityEdge::Quiet));
        assert_eq!(d.poll(60_200), None);
    }
}
