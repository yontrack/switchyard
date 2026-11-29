//! The timer service: the machine's `StartTimer` and `CancelTimer` effects, on the injected
//! clock (`commands.md` section 5, `state-machine.md` section 3).
//!
//! The table is the source of truth: whoever removes an entry (the timer's own sleeping task
//! when real time reaches the deadline, or `TestClock::advance`) is the one that fires it,
//! through the session's own task so the step stays serialised with every other input.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use switchyard_state::{EpochMs, TimerKind};
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::AbortHandle;

use crate::clock::ClockSource;
use crate::session::SessionMsg;

#[cfg_attr(not(feature = "test-clock"), allow(dead_code))]
struct Armed {
    generation: u64,
    deadline: EpochMs,
    tx: UnboundedSender<SessionMsg>,
    abort: AbortHandle,
}

/// One timer that is due, taken out of the table.
#[cfg_attr(not(feature = "test-clock"), allow(dead_code))]
pub(crate) struct Due {
    pub card_id: String,
    pub timer: TimerKind,
    pub generation: u64,
    pub deadline: EpochMs,
    pub tx: UnboundedSender<SessionMsg>,
}

pub(crate) struct Timers {
    clock: ClockSource,
    table: Mutex<HashMap<(String, TimerKind), Armed>>,
}

impl Timers {
    pub fn new(clock: ClockSource) -> Arc<Timers> {
        Arc::new(Timers {
            clock,
            table: Mutex::new(HashMap::new()),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<(String, TimerKind), Armed>> {
        self.table.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Arms the card's timer of this kind, replacing a previous one (the machine's generation
    /// rule: a start always supersedes).
    pub fn start(
        self: &Arc<Self>,
        card_id: &str,
        timer: TimerKind,
        generation: u64,
        after_ms: u64,
        tx: UnboundedSender<SessionMsg>,
    ) {
        let deadline = self
            .clock
            .now_ms()
            .saturating_add(i64::try_from(after_ms).unwrap_or(i64::MAX));
        let this = Arc::clone(self);
        let card = card_id.to_string();
        let fire_tx = tx.clone();
        let task = tokio::spawn(async move {
            // Real time: with the test clock a timer also fires on its own when real time
            // reaches its deadline; `advance` fires it earlier by removing the entry.
            tokio::time::sleep(Duration::from_millis(after_ms)).await;
            let fired = {
                let mut table = this.lock();
                match table.get(&(card.clone(), timer)) {
                    Some(armed) if armed.generation == generation => {
                        table.remove(&(card.clone(), timer))
                    }
                    _ => None,
                }
            };
            if fired.is_some() {
                let _ = fire_tx.send(SessionMsg::Timer {
                    timer,
                    generation,
                    ack: None,
                });
            }
        });
        let previous = self.lock().insert(
            (card_id.to_string(), timer),
            Armed {
                generation,
                deadline,
                tx,
                abort: task.abort_handle(),
            },
        );
        if let Some(previous) = previous {
            previous.abort.abort();
        }
    }

    /// Disarms the card's timer of this kind.
    pub fn cancel(&self, card_id: &str, timer: TimerKind) {
        if let Some(armed) = self.lock().remove(&(card_id.to_string(), timer)) {
            armed.abort.abort();
        }
    }

    /// Disarms every timer of the card (its process is gone).
    pub fn cancel_card(&self, card_id: &str) {
        let mut table = self.lock();
        let keys: Vec<_> = table
            .keys()
            .filter(|(c, _)| c == card_id)
            .cloned()
            .collect();
        for key in keys {
            if let Some(armed) = table.remove(&key) {
                armed.abort.abort();
            }
        }
    }

    pub fn cancel_all(&self) {
        for (_, armed) in self.lock().drain() {
            armed.abort.abort();
        }
    }

    /// Removes and returns every timer whose deadline is at or before now, ordered by
    /// (deadline, card ID, timer kind).
    #[cfg_attr(not(feature = "test-clock"), allow(dead_code))]
    pub fn take_due(&self) -> Vec<Due> {
        let now = self.clock.now_ms();
        let mut table = self.lock();
        let keys: Vec<_> = table
            .iter()
            .filter(|(_, a)| a.deadline <= now)
            .map(|(k, _)| k.clone())
            .collect();
        let mut due: Vec<Due> = keys
            .into_iter()
            .filter_map(|key| {
                let armed = table.remove(&key)?;
                armed.abort.abort();
                Some(Due {
                    card_id: key.0,
                    timer: key.1,
                    generation: armed.generation,
                    deadline: armed.deadline,
                    tx: armed.tx,
                })
            })
            .collect();
        due.sort_by(|a, b| {
            (a.deadline, &a.card_id, kind_order(a.timer)).cmp(&(
                b.deadline,
                &b.card_id,
                kind_order(b.timer),
            ))
        });
        due
    }
}

#[cfg_attr(not(feature = "test-clock"), allow(dead_code))]
fn kind_order(kind: TimerKind) -> usize {
    TimerKind::ALL
        .iter()
        .position(|k| *k == kind)
        .unwrap_or(usize::MAX)
}
