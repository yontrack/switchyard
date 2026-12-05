//! Remote Control per card (`commands.md` section 4.7, `adapter.md` section 5.9): the name
//! passed to the CLI, the pending command and when it is typed, and the grace period of the
//! `remoteControlInactive` notice.

use switchyard_agent::{remote_control_connect_input, remote_control_panel_input};
use switchyard_model::RemoteControlPending;
use switchyard_state::{CardNotice, EpochMs, SessionState};

use crate::inner::Inner;

/// How long after the request point (the spawn, or the typed `connect`) a `RemoteControl
/// { active: false }` output has to wait before it raises `remoteControlInactive`.
pub const REMOTE_CONTROL_GRACE_MS: i64 = 30_000;

/// The title is cut to this many characters in the Remote Control name.
const NAME_TITLE_CHARS: usize = 60;
/// The card ID is cut to this many characters in the Remote Control name.
const NAME_ID_CHARS: usize = 8;

/// `<title cut to 60 characters> · <first 8 characters of the card ID>`.
pub(crate) fn remote_control_name(title: &str, card_id: &str) -> String {
    let title: String = title.chars().take(NAME_TITLE_CHARS).collect();
    let id: String = card_id.chars().take(NAME_ID_CHARS).collect();
    format!("{title} \u{b7} {id}")
}

impl Inner {
    /// The switch of a card changed (`card_update`): recomputes `pending`, drops the notice
    /// when it went off, then types the command if the card is waiting for me.
    pub(crate) fn remote_control_switched(&self, card_id: &str, requested: bool) {
        let at = self.now();
        self.hub.publish(|p| {
            let Some(live) = p.live(card_id) else {
                return;
            };
            let is_live = live.status.state.is_live();
            p.edit_remote_control(card_id, at, |rc, since| {
                rc.requested = requested;
                rc.pending = if is_live {
                    match (requested, rc.active) {
                        (true, false) => Some(RemoteControlPending::Connect),
                        (false, true) => Some(RemoteControlPending::OpenPanel),
                        _ => None,
                    }
                } else {
                    None
                };
                // The grace period of a typed command starts when it is typed.
                if rc.pending == Some(RemoteControlPending::Connect) || !requested {
                    *since = None;
                }
            });
            if !requested {
                p.edit_core_notices(card_id, at, |list| {
                    list.retain(|n| *n != CardNotice::RemoteControlInactive);
                });
            }
        });
        self.remote_control_type_pending(card_id);
    }

    /// Types the pending command when the card is `waitingForMe`, then clears it. Never in any
    /// other state, so it never cuts into a turn or a permission dialog.
    pub(crate) fn remote_control_type_pending(&self, card_id: &str) {
        let Some(live) = self.hub.read_card(card_id) else {
            return;
        };
        let Some(pending) = live.remote_control.pending else {
            return;
        };
        if live.status.state != SessionState::WaitingForMe {
            return;
        }
        let Ok(handle) = self.session_handle(card_id) else {
            return;
        };
        let Some(writer) = handle.writer.get() else {
            return;
        };
        let bytes = match pending {
            RemoteControlPending::Connect => {
                let Ok(Some(card)) = self.db(|s| s.card_get(card_id)) else {
                    return;
                };
                remote_control_connect_input(&remote_control_name(&card.title, card_id))
            }
            RemoteControlPending::OpenPanel => remote_control_panel_input(),
        };
        let at: EpochMs = self.now();
        // Claim it under the lock, so two callers never type it twice.
        let claimed = self.hub.publish(|p| {
            let Some(live) = p.live(card_id) else {
                return false;
            };
            if live.status.state != SessionState::WaitingForMe
                || live.remote_control.pending != Some(pending)
            {
                return false;
            }
            p.edit_remote_control(card_id, at, |rc, since| {
                rc.pending = None;
                if pending == RemoteControlPending::Connect {
                    *since = Some(at);
                }
            });
            true
        });
        if claimed {
            // A full queue or a gone process: the exit or the next switch deals with it.
            let _ = writer.enqueue(bytes);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_the_cut_title_and_the_short_id() {
        assert_eq!(
            remote_control_name("Fix login", "3f9a1c2e-aaaa-bbbb"),
            "Fix login \u{b7} 3f9a1c2e"
        );
        let long = "\u{e9}".repeat(80);
        let name = remote_control_name(&long, "abc");
        assert_eq!(name, format!("{} \u{b7} abc", "\u{e9}".repeat(60)));
    }
}
