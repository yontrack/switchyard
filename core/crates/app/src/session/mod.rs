//! The session manager: one task per live session (`adapter.md` section 3).
//!
//! The task owns the pseudo-terminal, the screen model, the adapter session and the
//! `SessionMachine`. Relay deliveries, PTY bytes, polling, process exit, timers and commands
//! are serialised into it through one channel, so every machine step is in arrival order.

mod attach;
mod manager;
pub(crate) mod meta;
mod task;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use switchyard_agent::Delivery;
use switchyard_model::{CoreError, TerminalAttachResult};
use switchyard_platform::process::ExitInfo;
use switchyard_platform::pty::PtySize;
use switchyard_state::{StopRequester, TimerKind};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::{oneshot, watch};
use tokio::task::JoinHandle;

use crate::events::FrameSink;

pub(crate) use manager::pty_size;

/// The live sessions by card ID. Shared with the relay server's delivery sink.
pub(crate) type Sessions = Mutex<HashMap<String, Arc<SessionHandle>>>;

/// How the rest of the core reaches a live session.
pub(crate) struct SessionHandle {
    pub launch_id: String,
    pub tx: UnboundedSender<SessionMsg>,
    /// `true` once the task has finished: the process is gone and the exit is persisted.
    pub done: watch::Receiver<bool>,
    pub join: Mutex<Option<JoinHandle<()>>>,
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
    Write(Vec<u8>),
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
