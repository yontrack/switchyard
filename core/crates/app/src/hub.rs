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

use switchyard_model::{CardNoticesEvent, DataChange, DataChangedEvent};
use switchyard_state::{CardNotice, EpochMs, SessionStatus};
use tokio::sync::mpsc::UnboundedSender;

use crate::events::CoreEvent;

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
}

impl Live {
    pub fn new(status: SessionStatus) -> Live {
        Live {
            status,
            machine_notices: Vec::new(),
            core_notices: Vec::new(),
            live_seq: 0,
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
}

pub(crate) struct Hub {
    state: Mutex<HubState>,
    queue: UnboundedSender<CoreEvent>,
}

/// What a critical section may do.
pub(crate) struct Publisher<'a> {
    state: &'a mut HubState,
    queue: &'a UnboundedSender<CoreEvent>,
}

impl Publisher<'_> {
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
    pub fn new(queue: UnboundedSender<CoreEvent>) -> Hub {
        Hub {
            state: Mutex::new(HubState {
                seq: 0,
                cards: HashMap::new(),
            }),
            queue,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HubState> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// One critical section.
    pub fn publish<R>(&self, f: impl FnOnce(&mut Publisher<'_>) -> R) -> R {
        let mut guard = self.lock();
        let mut publisher = Publisher {
            state: &mut guard,
            queue: &self.queue,
        };
        f(&mut publisher)
    }

    /// The last `seq` assigned and a copy of every live record, in one critical section: the
    /// start of every read that returns a card DTO (`events.md` section 2, rule 4).
    pub fn read_all(&self) -> (u64, HashMap<String, Live>) {
        let guard = self.lock();
        (guard.seq, guard.cards.clone())
    }

    pub fn read_card(&self, card_id: &str) -> Option<Live> {
        self.lock().cards.get(card_id).cloned()
    }

    pub fn insert(&self, card_id: &str, live: Live) {
        self.lock().cards.insert(card_id.to_string(), live);
    }

    pub fn remove(&self, card_id: &str) {
        self.lock().cards.remove(card_id);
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
