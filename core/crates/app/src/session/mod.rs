//! The session manager: one task per live session (`adapter.md` section 3).
//!
//! The task owns the pseudo-terminal, the screen model, the adapter session and the
//! `SessionMachine`. Relay deliveries, PTY bytes, polling, process exit, timers and commands
//! are serialised into it through one channel, so every machine step is in arrival order.

pub(crate) mod attach;
pub(crate) mod io;
mod manager;
pub(crate) mod meta;
mod task;

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use switchyard_agent::Delivery;
use switchyard_model::{CoreError, ErrorCode, TerminalAttachResult};
use switchyard_platform::process::ExitInfo;
use switchyard_platform::pty::{PtySession, PtySize};
use switchyard_state::{StopRequester, TimerKind};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{oneshot, watch};
use tokio::task::JoinHandle;

use crate::error::err;
use crate::events::FrameSink;
use io::{OutputBudget, PtyWriter};

pub(crate) use manager::pty_size;

/// The live sessions by card ID. Shared with the relay server's delivery sink.
pub(crate) type Sessions = Mutex<HashMap<String, Arc<SessionHandle>>>;

/// How long a command waits for the session task to answer before it gives up. The task never
/// blocks on the terminal (writes go through [`PtyWriter`]), so a longer wait means it is
/// stuck or gone.
pub(crate) const REPLY_TIMEOUT: Duration = Duration::from_secs(5);

/// How the rest of the core reaches a live session.
///
/// The handle exists from the moment a start is accepted (a reservation, so a second start of
/// the same card is refused), before the process is spawned; `pty` and `writer` are set at
/// spawn.
pub(crate) struct SessionHandle {
    pub launch_id: String,
    pub tx: UnboundedSender<SessionMsg>,
    /// `true` once the task has finished: the process is gone and the exit is persisted.
    pub done: watch::Receiver<bool>,
    pub join: Mutex<Option<JoinHandle<()>>>,
    /// The process, for a stop that must work when the task does not answer.
    pub pty: OnceLock<Arc<PtySession>>,
    /// Keystrokes and pastes (`session_write`): they bypass the task, which only learns that
    /// input happened.
    pub writer: OnceLock<PtyWriter>,
    /// An `InputSeen` message is already queued for the task (at most one at a time).
    pub input_seen: AtomicBool,
    /// Terminal output queued for the task, bounded.
    pub output: Arc<OutputBudget>,
}

impl SessionHandle {
    /// Sends a message that carries a reply channel and waits for the answer, at most
    /// [`REPLY_TIMEOUT`].
    pub(crate) async fn ask<T>(
        &self,
        make: impl FnOnce(oneshot::Sender<T>) -> SessionMsg,
    ) -> Result<T, CoreError> {
        let not_live = || err(ErrorCode::SessionNotLive, "the card has no live process");
        let (reply, answer) = oneshot::channel();
        self.tx.send(make(reply)).map_err(|_| not_live())?;
        match tokio::time::timeout(REPLY_TIMEOUT, answer).await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(_)) => Err(not_live()),
            Err(_) => Err(err(
                ErrorCode::Internal,
                "the session did not answer in time",
            )),
        }
    }
}

/// Everything a session task reacts to.
pub(crate) enum SessionMsg {
    /// Bytes read from the pseudo-terminal.
    Pty(Vec<u8>),
    /// The reader reached the end of the terminal output.
    PtyEof,
    /// The child exited (the platform's reaper thread).
    ChildExited(ExitInfo),
    /// A hook or status line body from the relay server.
    Delivery(Delivery),
    /// One poll now (`TestClock::advance`, step 2).
    #[cfg_attr(not(feature = "test-clock"), allow(dead_code))]
    Poll {
        ack: oneshot::Sender<()>,
    },
    /// A timer is due.
    Timer {
        timer: TimerKind,
        generation: u64,
        ack: Option<oneshot::Sender<()>>,
    },
    Stop {
        by: StopRequester,
        reply: oneshot::Sender<()>,
    },
    /// Keystrokes were queued for the child (the adapter's terminal activity fallback).
    InputSeen,
    Resize {
        size: PtySize,
        reply: oneshot::Sender<Result<(), CoreError>>,
    },
    Attach {
        size: PtySize,
        sink: Box<dyn FrameSink>,
        reply: oneshot::Sender<Result<TerminalAttachResult, CoreError>>,
    },
    Detach {
        attachment_id: String,
    },
    Ack {
        attachment_id: String,
        seq: u64,
    },
    SetConfig(switchyard_state::MachineConfig),
    /// Stop everything without persisting anything more (a simulated crash, or the core
    /// shutting down): the process is terminated and the task ends.
    Abort {
        ack: oneshot::Sender<()>,
    },
}
