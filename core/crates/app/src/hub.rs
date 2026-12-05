//! The live hub (`events.md` section 2): the one lock of the `AppCore` that guards the `seq`
//! counter, every card's live record (status, notices, `liveSeq`) and the sending side of the
//! emitter queue.
//!
//! Rules kept here: every event gets its `seq` and is queued inside one critical section, so
//! queue order is `seq` order across all cards; a step that changes a card's status or
//! notices updates the live record in the same critical section; the lock is never held
//! across I/O, a database transaction or an `.await` (the closures given to [`Hub::publish`]
//! are plain synchronous code).

use std::collections::HashMap;
use std::sync::Mutex;

use switchyard_model::{
    CardNoticesEvent, CardRemoteControlEvent, DataChange, DataChangedEvent, KeepAwakeEvent,
    RemoteControlStatus,
};
use switchyard_state::{CardNotice, EpochMs, SessionStatus};
use tokio::sync::mpsc::UnboundedSender;

use std::sync::Arc;

use crate::awake::working_sessions;
use crate::events::{CoreEvent, PowerControl};

/// A card's in-memory status and notices.
#[derive(Debug, Clone)]
pub(crate) struct Live {
    pub status: SessionStatus,
    /// Owned by the machine (`state-machine.md` section 7).
    pub machine_notices: Vec<CardNotice>,
    /// Owned by the core: shared directory, untested CLI version, transcript unavailable.
    pub core_notices: Vec<CardNotice>,
    /// `seq` of the last `sy:card-status` or `sy:card-notices` of this card in this run.
    pub live_seq: u64,
    /// Remote Control (`commands.md` section 4.7): `requested` mirrors the card's switch,
    /// `active` and `pending` are live state.
    pub remote_control: RemoteControlStatus,
    /// The request point of the grace period of the `remoteControlInactive` notice: the spawn,
    /// or the moment a `connect` was typed. `None` until there is one.
    pub remote_control_since: Option<EpochMs>,
}

impl Live {
    pub fn new(status: SessionStatus, remote_control_requested: bool) -> Live {
        Live {
            status,
            machine_notices: Vec::new(),
            core_notices: Vec::new(),
            live_seq: 0,
            remote_control: RemoteControlStatus {
                requested: remote_control_requested,
                active: false,
                pending: None,
            },
            remote_control_since: None,
        }
    }

    /// `CardSummary.notices`: the machine's, then the core's.
    pub fn merged_notices(&self) -> Vec<CardNotice> {
        let mut all = self.machine_notices.clone();
        all.extend(self.core_notices.iter().cloned());
        all
    }
}

struct HubState {
    seq: u64,
    cards: HashMap<String, Live>,
    /// `Settings.keepAwake`.
    keep_awake: bool,
    /// The sessions keeping the computer awake, as last announced by `sy:keep-awake`.
    awake_sessions: usize,
}

pub(crate) struct Hub {
    state: Mutex<HubState>,
    queue: UnboundedSender<CoreEvent>,
    power: Arc<dyn PowerControl>,
    /// The count last given to `power`. Held while `power` is called, so the calls follow the
    /// order of the counts.
    power_applied: Mutex<usize>,
}

/// What a critical section may do.
pub(crate) struct Publisher<'a> {
    state: &'a mut HubState,
    queue: &'a UnboundedSender<CoreEvent>,
}

impl Publisher<'_> {
    /// Recounts the working sessions at the end of a critical section and announces a change
    /// (`sy:keep-awake`).
    fn settle_awake(&mut self) {
        let n = working_sessions(
            self.state.keep_awake,
            self.state.cards.values().map(|l| l.status.state),
        );
        if n != self.state.awake_sessions {
            self.state.awake_sessions = n;
            let sessions = u32::try_from(n).unwrap_or(u32::MAX);
            self.emit(|seq| CoreEvent::KeepAwake(KeepAwakeEvent { seq, sessions }));
        }
    }

    /// Assigns the next `seq`, queues the event built with it, and returns the `seq`.
    pub fn emit(&mut self, build: impl FnOnce(u64) -> CoreEvent) -> u64 {
        self.state.seq += 1;
        let seq = self.state.seq;
        // The emitter task may be gone while the core shuts down: nothing to deliver then.
        let _ = self.queue.send(build(seq));
        seq
    }

    pub fn live(&mut self, card_id: &str) -> Option<&mut Live> {
        self.state.cards.get_mut(card_id)
    }

    /// Sets the card's live `liveSeq`.
    pub fn touch(&mut self, card_id: &str, seq: u64) {
        if let Some(live) = self.state.cards.get_mut(card_id) {
            live.live_seq = seq;
        }
    }

    /// Edits the card's Remote Control status (`sy:card-remote-control` when it changed) and
    /// returns the live record's request point, which the closure may also move.
    pub fn edit_remote_control(
        &mut self,
        card_id: &str,
        at: EpochMs,
        edit: impl FnOnce(&mut RemoteControlStatus, &mut Option<EpochMs>),
    ) {
        let Some(live) = self.state.cards.get_mut(card_id) else {
            return;
        };
        let before = live.remote_control;
        edit(&mut live.remote_control, &mut live.remote_control_since);
        let after = live.remote_control;
        if before == after {
            return;
        }
        let seq = self.emit(|seq| {
            CoreEvent::CardRemoteControl(CardRemoteControlEvent {
                seq,
                card_id: card_id.to_string(),
                remote_control: after,
                at,
            })
        });
        self.touch(card_id, seq);
    }

    /// The process is gone or about to start: not active, nothing pending, no notice, and a
    /// request point only when `since` is given.
    pub fn reset_remote_control(&mut self, card_id: &str, at: EpochMs, since: Option<EpochMs>) {
        self.edit_remote_control(card_id, at, |rc, point| {
            rc.active = false;
            rc.pending = None;
            *point = since;
        });
        self.edit_core_notices(card_id, at, |list| {
            list.retain(|n| *n != CardNotice::RemoteControlInactive);
        });
    }

    /// Edits the core-owned notices in place (`sy:card-notices` when the list changed).
    pub fn edit_core_notices(
        &mut self,
        card_id: &str,
        at: EpochMs,
        edit: impl FnOnce(&mut Vec<CardNotice>),
    ) {
        let Some(live) = self.state.cards.get(card_id) else {
            return;
        };
        let mut notices = live.core_notices.clone();
        edit(&mut notices);
        self.set_core_notices(card_id, notices, at);
    }

    /// Replaces the core-owned notices (`sy:card-notices` when the merged list changed).
    pub fn set_core_notices(&mut self, card_id: &str, notices: Vec<CardNotice>, at: EpochMs) {
        let Some(live) = self.state.cards.get_mut(card_id) else {
            return;
        };
        if live.core_notices == notices {
            return;
        }
        live.core_notices = notices;
        let merged = live.merged_notices();
        let seq = self.emit(|seq| {
            CoreEvent::CardNotices(CardNoticesEvent {
                seq,
                card_id: card_id.to_string(),
                notices: merged,
                at,
            })
        });
        self.touch(card_id, seq);
    }
}

impl Hub {
    pub fn new(
        queue: UnboundedSender<CoreEvent>,
        power: Arc<dyn PowerControl>,
        keep_awake: bool,
    ) -> Hub {
        Hub {
            state: Mutex::new(HubState {
                seq: 0,
                cards: HashMap::new(),
                keep_awake,
                awake_sessions: 0,
            }),
            queue,
            power,
            power_applied: Mutex::new(0),
        }
    }

    /// `Settings.keepAwake` changed.
    pub fn set_keep_awake(&self, enabled: bool) {
        self.publish(|p| p.state.keep_awake = enabled);
    }

    /// Gives the power control the current count if it changed. Called after each critical
    /// section, with the hub lock released (the call may block briefly).
    fn apply_power(&self) {
        let mut applied = crate::inner::lock(&self.power_applied);
        let n = self.lock().awake_sessions;
        if *applied != n {
            *applied = n;
            self.power.keep_awake(n);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HubState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// One critical section.
    pub fn publish<R>(&self, f: impl FnOnce(&mut Publisher<'_>) -> R) -> R {
        let result = {
            let mut guard = self.lock();
            let mut publisher = Publisher {
                state: &mut guard,
                queue: &self.queue,
            };
            let result = f(&mut publisher);
            publisher.settle_awake();
            result
        };
        self.apply_power();
        result
    }

    /// The last `seq` assigned and a copy of every live record, in one critical section: the
    /// start of every read that returns a card DTO (`events.md` section 2, rule 4).
    pub fn read_all(&self) -> (u64, HashMap<String, Live>) {
        let guard = self.lock();
        (guard.seq, guard.cards.clone())
    }

    /// [`Hub::read_all`] and the sessions keeping the computer awake, in one critical section.
    pub fn read_all_awake(&self) -> (u64, HashMap<String, Live>, usize) {
        let guard = self.lock();
        (guard.seq, guard.cards.clone(), guard.awake_sessions)
    }

    pub fn read_card(&self, card_id: &str) -> Option<Live> {
        self.lock().cards.get(card_id).cloned()
    }

    pub fn insert(&self, card_id: &str, live: Live) {
        self.publish(|p| {
            p.state.cards.insert(card_id.to_string(), live);
        });
    }

    pub fn remove(&self, card_id: &str) {
        self.publish(|p| {
            p.state.cards.remove(card_id);
        });
    }

    /// `sy:data-changed` for committed changes. Skipped when there are none.
    pub fn data_changed(&self, changes: Vec<DataChange>) {
        if changes.is_empty() {
            return;
        }
        self.publish(|p| {
            p.emit(|seq| CoreEvent::DataChanged(DataChangedEvent { seq, changes }));
        });
    }
}
