//! The session task: one per live session (`adapter.md` section 3).
//!
//! Everything that can change a card's session is serialised through this task: relay
//! deliveries, PTY bytes, polling, timers, stop, process exit. A machine step, its
//! persistence (one transaction with the event-log row) and its events (under the one global
//! hub lock) happen here, in that order, for every input.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use switchyard_agent::{
    AdapterNotice, AdapterOutput, AgentAdapter, AgentSession, DeliveryKind, LaunchSpec,
    SessionEvidence,
};
use switchyard_model::{
    CardNoticesEvent, CardStatusEvent, CauseSource, DetachReason, ErrorCode, EvidenceKind,
    ExitOutcome, NotificationEvent, RemoteControlPending, SessionExitedEvent, SessionMetadataEvent,
    StatusCause, TerminalAttachResult,
};
use switchyard_platform::process::{ExitInfo, terminate};
use switchyard_platform::pty::{PtySession, PtySize};
use switchyard_state::{
    CardNotice, Disposition, Effect, EpochMs, MachineEvent, MachineEventType, MachineInput,
    NotificationKind, SessionMachine, SessionState, SessionStatus, StepOutput, StopRequester,
    StuckReason,
};
use switchyard_store::{NewCostSnapshot, NewSessionEvent};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::sync::{oneshot, watch};

use super::attach::Attachment;
use super::io::InputRefused;
use super::meta::{METADATA_EVENT_INTERVAL, MetaState, STATUS_LINE_COST_INTERVAL_MS, from_state};
use super::{SessionHandle, SessionMsg};
use crate::error::err;
use crate::events::CoreEvent;
use crate::inner::{Inner, lock, new_id};
use crate::remote_control::REMOTE_CONTROL_GRACE_MS;
use crate::screen::ScreenModel;

/// Signal-only status refreshes are emitted at most this often per card (`events.md` section 3).
const SIGNAL_REFRESH_MS: i64 = 15_000;
/// After the child exits, how long to wait for the rest of its output (a grandchild may hold
/// the terminal open).
const DRAIN_GRACE: Duration = Duration::from_millis(250);
/// The stop sequence: SIGTERM to the group, then SIGKILL after this long (`adapter.md` section 9).
const STOP_GRACE: Duration = Duration::from_secs(5);

pub(crate) struct TaskInit {
    pub inner: Arc<Inner>,
    pub card_id: String,
    pub session_id: String,
    pub launch_id: String,
    pub cli_session_id: Option<String>,
    pub machine: SessionMachine,
    pub adapter: Arc<dyn AgentAdapter>,
    pub session: Box<dyn AgentSession>,
    pub spec: LaunchSpec,
    pub pty: Arc<PtySession>,
    pub size: PtySize,
    pub resume: bool,
    pub initial_prompt: bool,
    pub hooks_expected: bool,
    pub tx: UnboundedSender<SessionMsg>,
    pub handle: Arc<SessionHandle>,
    pub done: watch::Sender<bool>,
    pub processed: Arc<AtomicU64>,
    pub ready: oneshot::Sender<SessionStatus>,
    pub spawned_at: EpochMs,
}

struct Task {
    inner: Arc<Inner>,
    card_id: String,
    session_id: String,
    launch_id: String,
    cli_session_id: Option<String>,
    machine: SessionMachine,
    adapter: Arc<dyn AgentAdapter>,
    session: Box<dyn AgentSession>,
    spec: LaunchSpec,
    pty: Arc<PtySession>,
    tx: UnboundedSender<SessionMsg>,
    handle: Arc<SessionHandle>,
    screen: ScreenModel,
    attach: Option<Attachment>,
    child_exit: Option<ExitInfo>,
    eof: bool,
    exit_deadline: Option<Instant>,
    stop_by: Option<StopRequester>,
    processed: Arc<AtomicU64>,
    spawned_at: EpochMs,
    last_status_persist: EpochMs,
    last_emit_ms: EpochMs,
    signal_dirty: Option<StatusCause>,
    meta: MetaState,
    model_from_cli: bool,
    meta_dirty: bool,
    last_meta_emit: Option<Instant>,
    pending_statusline_cost: Option<NewCostSnapshot>,
    last_statusline_snapshot_at: Option<EpochMs>,
    degraded_marked: bool,
}

enum Flow {
    Continue,
    Stop,
    /// A step panicked: the task recovers (see [`Task::recover`]) and ends.
    Panicked,
}

/// The wire `MachineEventType` of an event, taken from its serialised `type` tag so the two can
/// never disagree.
pub(crate) fn event_type_of(event: &MachineEvent) -> MachineEventType {
    serde_json::to_value(event)
        .ok()
        .and_then(|v| v.get("type").cloned())
        .and_then(|t| serde_json::from_value(t).ok())
        .unwrap_or(MachineEventType::OtherHook)
}

/// `cause.source` by event (`events.md` section 3).
pub(crate) fn cause_source(event_type: MachineEventType) -> CauseSource {
    use MachineEventType as E;
    match event_type {
        E::StatusLine => CauseSource::StatusLine,
        E::TranscriptRejected | E::TranscriptInterrupted | E::TranscriptActivity => {
            CauseSource::Transcript
        }
        E::TerminalBusy | E::TerminalQuiet => CauseSource::Terminal,
        E::ProcessExited | E::ProcessLost => CauseSource::Process,
        E::TimerFired => CauseSource::Timer,
        E::Launched | E::StopRequested => CauseSource::App,
        _ => CauseSource::Hook,
    }
}

/// The fixed notification text per kind (`events.md` section 3). Never prompt or terminal
/// content.
pub(crate) fn notification_body(kind: NotificationKind, status: &SessionStatus) -> String {
    match kind {
        NotificationKind::NeedsPermission => "Needs permission".to_string(),
        NotificationKind::WaitingForMe => "Waiting for you".to_string(),
        NotificationKind::Stuck => {
            let reason = match status.stuck_reason {
                Some(StuckReason::Silence { .. }) | None => "silent",
                Some(StuckReason::ToolTimeout { .. }) => "tool running too long",
                Some(StuckReason::RepeatedToolFailures { .. }) => "repeated tool failures",
                Some(StuckReason::RateLimit) => "rate limited",
            };
            format!("Stuck: {reason}")
        }
        NotificationKind::Failed => match status.exit.as_ref() {
            Some(exit) => match (exit.code, exit.signal) {
                (_, Some(signal)) => format!("Failed (exit signal {signal})"),
                (Some(code), None) => format!("Failed (exit {code})"),
                (None, None) => "Failed (exit unknown)".to_string(),
            },
            None => "Failed".to_string(),
        },
        NotificationKind::AnswerPrompt => "Answer the prompt in the terminal".to_string(),
    }
}

struct Stepped {
    out: StepOutput,
    event_type: MachineEventType,
    at: EpochMs,
}

pub(crate) async fn run(init: TaskInit, mut rx: UnboundedReceiver<SessionMsg>) {
    let TaskInit {
        inner,
        card_id,
        session_id,
        launch_id,
        cli_session_id,
        machine,
        adapter,
        session,
        spec,
        pty,
        size,
        resume,
        initial_prompt,
        hooks_expected,
        tx,
        handle,
        done,
        processed,
        ready,
        spawned_at,
    } = init;
    let mut task = Task {
        inner,
        card_id,
        session_id,
        launch_id,
        cli_session_id,
        machine,
        adapter,
        session,
        spec,
        pty,
        tx,
        handle,
        screen: ScreenModel::new(size.cols, size.rows),
        attach: None,
        child_exit: None,
        eof: false,
        exit_deadline: None,
        stop_by: None,
        processed,
        spawned_at,
        last_status_persist: spawned_at,
        last_emit_ms: spawned_at,
        signal_dirty: None,
        meta: MetaState::default(),
        model_from_cli: false,
        meta_dirty: false,
        last_meta_emit: None,
        pending_statusline_cost: None,
        last_statusline_snapshot_at: None,
        degraded_marked: false,
    };
    #[cfg(feature = "test-clock")]
    task.take_screen_fault();

    // Step 6 of `session_start`: the machine learns the process exists. A panic here is
    // contained like any other: the process is stopped, the card ends `failed`, and the start
    // fails (the `ready` sender is dropped unanswered).
    let launched = catch_unwind(AssertUnwindSafe(|| {
        #[cfg(feature = "test-clock")]
        task.fault_before_ready();
        let at = task.inner.now();
        task.apply(
            at,
            MachineEvent::Launched {
                resume,
                initial_prompt,
                hooks_expected,
            },
        );
    }));
    if launched.is_err() {
        task.recover("before ready").await;
        let _ = done.send(true);
        return;
    }
    let _ = ready.send(task.machine.status());

    let mut poll = tokio::time::interval(Duration::from_millis(200));
    poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        let flush_at = task.attach.as_ref().and_then(|a| a.flush_at);
        let exit_deadline = task.exit_deadline;
        let flow = tokio::select! {
            msg = rx.recv() => match msg {
                Some(SessionMsg::Abort { ack }) => {
                    task.abort().await;
                    let _ = ack.send(());
                    Flow::Stop
                }
                Some(msg) => task.guarded(|t| t.handle(msg)),
                None => Flow::Stop,
            },
            _ = poll.tick() => task.guarded(|t| {
                t.poll_once();
                Flow::Continue
            }),
            () = sleep_until(flush_at) => task.guarded(|t| {
                t.flush_attachment();
                Flow::Continue
            }),
            () = sleep_until(exit_deadline) => Flow::Continue,
        };
        match flow {
            Flow::Continue => {}
            Flow::Stop => break,
            Flow::Panicked => {
                task.recover("running").await;
                break;
            }
        }
        if task.child_exit.is_some()
            && (task.eof || task.exit_deadline.is_some_and(|d| Instant::now() >= d))
        {
            if matches!(
                task.guarded(|t| {
                    t.finish();
                    Flow::Continue
                }),
                Flow::Panicked
            ) {
                task.recover("finishing").await;
            }
            break;
        }
    }
    let _ = done.send(true);
}

async fn sleep_until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await,
        None => std::future::pending::<()>().await,
    }
}

impl Task {
    /// Runs one step with panics contained: the task is the only owner of the machine and of
    /// the adapter session, so a panic must not leave the card live for ever with its process
    /// running. Nothing about the panic but the card is logged.
    fn guarded(&mut self, step: impl FnOnce(&mut Task) -> Flow) -> Flow {
        match catch_unwind(AssertUnwindSafe(|| step(self))) {
            Ok(flow) => flow,
            Err(_) => {
                tracing::error!(card = %self.card_id, "a session task step panicked");
                Flow::Panicked
            }
        }
    }

    /// A task step failed with a panic: stops the process group, feeds the machine the exit
    /// (`processExited` with no code and no signal: the platform could not classify it, T28d, so
    /// the card ends `failed` unless a stop was requested), and does the cleanup of a normal
    /// exit. If even that panics, the minimum is done and the card is handed to the T29 rule.
    async fn recover(&mut self, phase: &str) {
        tracing::error!(card = %self.card_id, phase, "recovering a failed session task");
        let pty = Arc::clone(&self.pty);
        let _ = tokio::task::spawn_blocking(move || terminate(&pty, Duration::from_secs(2))).await;
        self.child_exit = Some(ExitInfo {
            code: None,
            signal: None,
        });
        self.eof = true;
        let finished = catch_unwind(AssertUnwindSafe(|| {
            // A panic before the machine learned about the process: it must be live for the
            // exit to count.
            if !self.machine.status().state.is_live() {
                let at = self.inner.now();
                self.apply(
                    at,
                    MachineEvent::Launched {
                        resume: false,
                        initial_prompt: false,
                        hooks_expected: false,
                    },
                );
            }
            self.finish();
        }));
        if finished.is_err() {
            tracing::error!(card = %self.card_id, "the recovery of a session task panicked");
            self.emergency_cleanup();
        }
    }

    /// The last resort: no machine, no persistence of this launch's steps. The process is
    /// already stopped; the registry, the timers, the runtime directory and the map are
    /// cleaned, and the card is handed to the `processLost` rule so it does not stay live.
    fn emergency_cleanup(&mut self) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let _ = self.adapter.cleanup(&self.spec);
        }));
        self.inner
            .registry
            .unregister(&self.card_id, &self.launch_id);
        self.inner.timers.cancel_card(&self.card_id);
        let _ = std::fs::remove_dir_all(self.inner.data.runtime_dir(&self.launch_id));
        self.inner.remove_session(&self.card_id, &self.launch_id);
        self.drop_attachment();
        self.inner.lose_card(&self.card_id);
    }

    fn handle(&mut self, msg: SessionMsg) -> Flow {
        #[cfg(feature = "test-clock")]
        self.fault_on_message();
        match msg {
            SessionMsg::Pty(bytes) => self.on_pty(&bytes),
            SessionMsg::PtyEof => self.eof = true,
            SessionMsg::ChildExited(info) => {
                self.child_exit = Some(info);
                if !self.eof {
                    self.exit_deadline = Some(Instant::now() + DRAIN_GRACE);
                }
            }
            SessionMsg::Delivery(delivery) => {
                if delivery.launch_id == self.launch_id {
                    let at = delivery.at;
                    let outputs = match delivery.kind {
                        DeliveryKind::Hook => {
                            self.session.on_hook(&delivery.body, &delivery.ctx, at)
                        }
                        DeliveryKind::StatusLine => {
                            self.session
                                .on_status_line(&delivery.body, &delivery.ctx, at)
                        }
                    };
                    self.handle_outputs(outputs, at);
                }
                // Counted when handled, dropped bodies included (`DeliveryCounts::processed`).
                self.processed.fetch_add(1, Ordering::SeqCst);
            }
            SessionMsg::Poll { ack } => {
                self.poll_once();
                let _ = ack.send(());
            }
            SessionMsg::Timer {
                timer,
                generation,
                ack,
            } => {
                let at = self.inner.now();
                self.apply(at, MachineEvent::TimerFired { timer, generation });
                if let Some(ack) = ack {
                    let _ = ack.send(());
                }
            }
            SessionMsg::Stop { by, reply } => {
                self.stop(by);
                let _ = reply.send(());
            }
            SessionMsg::InputSeen => {
                // The bytes themselves went to the writer thread from `session_write`.
                self.handle.input_seen.store(false, Ordering::SeqCst);
                let at = self.inner.now();
                self.session.on_pty_input(at);
            }
            SessionMsg::Resize { size, reply } => {
                let _ = reply.send(self.resize(size));
            }
            SessionMsg::Attach { size, sink, reply } => {
                let _ = reply.send(self.attach(size, sink));
            }
            SessionMsg::Detach { attachment_id } => {
                if self.attach.as_ref().is_some_and(|a| a.id == attachment_id) {
                    if let Some(a) = self.attach.as_mut() {
                        a.flush();
                        a.send_detached(DetachReason::Requested);
                    }
                    self.drop_attachment();
                }
            }
            SessionMsg::Ack { attachment_id, seq } => {
                let alive = match self.attach.as_mut() {
                    Some(a) if a.id == attachment_id => a.ack(seq, &mut self.screen),
                    _ => true,
                };
                if !alive {
                    self.drop_attachment();
                }
            }
            SessionMsg::SetConfig(config) => self.machine.set_config(config),
            // Handled by the loop, which can await.
            SessionMsg::Abort { ack } => {
                let _ = ack.send(());
                return Flow::Stop;
            }
        }
        Flow::Continue
    }

    // ---- terminal -----------------------------------------------------------------------

    fn on_pty(&mut self, bytes: &[u8]) {
        self.handle.output.release(bytes.len());
        let at = self.inner.now();
        self.session.on_pty_output(bytes.len(), at);
        // With a view attached xterm.js answers terminal queries; otherwise the core does. The
        // replies go to the writer thread: a child that does not read must not stop the task.
        // A reply that does not fit is dropped (a full queue means the child ignores input).
        let replies = self.screen.feed(bytes, self.attach.is_none());
        if let Some(writer) = self.handle.writer.get() {
            for reply in replies {
                if writer.enqueue(reply) == Err(InputRefused::Closed) {
                    break;
                }
            }
        }
        if let Some(a) = self.attach.as_mut()
            && !a.push_output(bytes)
        {
            self.drop_attachment();
        }
    }

    fn flush_attachment(&mut self) {
        if let Some(a) = self.attach.as_mut()
            && !a.flush()
        {
            self.drop_attachment();
        }
    }

    fn drop_attachment(&mut self) {
        if let Some(a) = self.attach.take() {
            lock(&self.inner.attachments).remove(&a.id);
        }
    }

    fn resize(&mut self, size: PtySize) -> Result<(), switchyard_model::CoreError> {
        self.pty
            .resize(size)
            .map_err(|_| err(ErrorCode::Internal, "the terminal could not be resized"))?;
        self.screen.resize(size.cols, size.rows);
        if let Some(a) = self.attach.as_mut() {
            let ok = a.flush() && a.send_resized(size.cols, size.rows);
            if !ok {
                self.drop_attachment();
            }
        }
        Ok(())
    }

    fn attach(
        &mut self,
        size: PtySize,
        sink: Box<dyn crate::events::FrameSink>,
    ) -> Result<TerminalAttachResult, switchyard_model::CoreError> {
        if let Some(mut old) = self.attach.take() {
            old.flush();
            old.send_detached(DetachReason::Replaced);
            lock(&self.inner.attachments).remove(&old.id);
        }
        if self.pty.size() != size {
            self.pty
                .resize(size)
                .map_err(|_| err(ErrorCode::Internal, "the terminal could not be resized"))?;
        }
        if self.screen.size() != (size.cols, size.rows) {
            self.screen.resize(size.cols, size.rows);
        }
        let id = new_id();
        let mut attachment = Attachment::new(id.clone(), sink);
        if attachment.send_snapshot(&mut self.screen) {
            lock(&self.inner.attachments).insert(id.clone(), self.card_id.clone());
            self.attach = Some(attachment);
        }
        // A sink that is already gone: the attachment is dropped as if detached.
        Ok(TerminalAttachResult {
            attachment_id: id,
            launch_id: self.launch_id.clone(),
        })
    }

    // ---- stop and exit ------------------------------------------------------------------

    fn stop(&mut self, by: StopRequester) {
        if self.child_exit.is_some() {
            return;
        }
        let at = self.inner.now();
        self.stop_by.get_or_insert(by);
        self.apply(at, MachineEvent::StopRequested { by });
        let pty = Arc::clone(&self.pty);
        // The sequence waits up to the grace period; the exit arrives as `ChildExited`.
        tokio::task::spawn_blocking(move || {
            let _ = terminate(&pty, STOP_GRACE);
        });
    }

    async fn abort(&mut self) {
        let pty = Arc::clone(&self.pty);
        let _ = tokio::task::spawn_blocking(move || terminate(&pty, Duration::from_secs(2))).await;
        let _ = self.adapter.cleanup(&self.spec);
        self.inner
            .registry
            .unregister(&self.card_id, &self.launch_id);
        self.inner.timers.cancel_card(&self.card_id);
        self.drop_attachment();
    }

    /// The process is gone and its output drained: the last step of the launch.
    fn finish(&mut self) {
        let Some(exit) = self.child_exit else {
            return;
        };
        let at = self.inner.now();
        if let Some(a) = self.attach.as_mut() {
            a.flush();
            // A view that is behind never saw the tail of the output: it gets the final screen
            // before `exited`, so the screen it keeps is the real last one.
            if a.is_lagging() {
                a.send_snapshot(&mut self.screen);
            }
        }
        // One last poll: the CLI writes its final cost-state record just before it exits, and
        // the regular 200 ms poll may not have seen it yet.
        self.poll_once();
        self.flush_pending_cost(at);
        let stepped = self.step(
            at,
            MachineEvent::ProcessExited {
                code: exit.code,
                signal: exit.signal,
            },
        );
        // Cleanup before the final status is published, so a client that sees `ended` can start
        // the card again at once.
        let _ = self.adapter.cleanup(&self.spec);
        self.inner
            .registry
            .unregister(&self.card_id, &self.launch_id);
        self.inner.timers.cancel_card(&self.card_id);
        // Only the launch's own runtime directory (`adapter.md` section 10). Never the
        // working directory, which a launch without files (Generic) would otherwise point at.
        let _ = std::fs::remove_dir(self.inner.data.runtime_dir(&self.launch_id));
        self.inner.remove_session(&self.card_id, &self.launch_id);
        let machine = self.machine.clone();
        lock(&self.inner.machines).insert(self.card_id.clone(), machine);

        let status = stepped.out.status.clone();
        let outcome = if status.state == SessionState::Failed {
            ExitOutcome::Failed
        } else {
            ExitOutcome::Ended
        };
        let flags = self.inner.flags_for(&self.card_id, status.state);
        let exit_summary = status.exit.clone();
        self.publish(&stepped, exit_summary.clone().map(|e| (outcome, e, flags)));
        if let Some(a) = self.attach.as_mut()
            && let Some(summary) = exit_summary
        {
            a.send_exited(summary);
        }
        self.drop_attachment();
        self.flush_meta(true);
        self.inner.recompute_shared_directories();
    }

    // ---- machine steps ------------------------------------------------------------------

    /// Step, persist, run effects. Publishing is separate so the exit can order its cleanup.
    fn step(&mut self, at: EpochMs, event: MachineEvent) -> Stepped {
        let event_type = event_type_of(&event);
        let out = self.machine.step(MachineInput {
            at,
            event: event.clone(),
        });
        self.persist(at, event_type, &event, &out);
        for effect in &out.effects {
            match *effect {
                Effect::StartTimer {
                    timer,
                    generation,
                    after_ms,
                } => self.inner.timers.start(
                    &self.card_id,
                    timer,
                    generation,
                    after_ms,
                    self.tx.clone(),
                ),
                Effect::CancelTimer { timer, .. } => self.inner.timers.cancel(&self.card_id, timer),
                Effect::Notify { .. } => {}
            }
        }
        Stepped {
            out,
            event_type,
            at,
        }
    }

    fn apply(&mut self, at: EpochMs, event: MachineEvent) {
        let stepped = self.step(at, event);
        self.publish(&stepped, None);
    }

    fn persist(
        &mut self,
        at: EpochMs,
        event_type: MachineEventType,
        event: &MachineEvent,
        out: &StepOutput,
    ) {
        let refresh_due = out.signal_changed
            && !out.changed
            && at - self.last_status_persist >= SIGNAL_REFRESH_MS;
        let write_status = out.changed || refresh_due;
        let degraded =
            !self.degraded_marked && self.machine.notices().contains(&CardNotice::DegradedMode);
        let exited = matches!(
            event_type,
            MachineEventType::ProcessExited | MachineEventType::ProcessLost
        ) && matches!(out.status.state, SessionState::Ended | SessionState::Failed);
        let outcome = if out.status.state == SessionState::Failed {
            ExitOutcome::Failed
        } else {
            ExitOutcome::Ended
        };
        let pending = if exited {
            self.pending_statusline_cost.take()
        } else {
            None
        };
        let result = {
            let mut store = lock(&self.inner.store);
            store.in_transaction(|s| {
                s.session_event_insert(&NewSessionEvent {
                    session_id: &self.session_id,
                    launch_id: &self.launch_id,
                    at,
                    source: cause_source(event_type),
                    event,
                    disposition: out.disposition,
                    state_before: out.previous,
                    state_after: out.status.state,
                    row_id: out.row,
                })?;
                if write_status {
                    s.card_write_status(&self.card_id, &out.status)?;
                }
                if matches!(event, MachineEvent::SessionStarted { .. })
                    && out.disposition != Disposition::Stale
                {
                    s.launch_set_session_start(&self.launch_id, at)?;
                }
                if degraded {
                    s.launch_set_degraded(&self.launch_id)?;
                }
                if exited {
                    if let Some(snapshot) = &pending {
                        s.cost_snapshot_insert(snapshot)?;
                    }
                    if let Some(exit) = &out.status.exit {
                        s.launch_finish(&self.launch_id, exit, outcome)?;
                    }
                    s.session_set_ended(&self.session_id, at)?;
                }
                Ok(())
            })
        };
        match result {
            Ok(()) => {
                if write_status {
                    self.last_status_persist = at;
                }
                if degraded {
                    self.degraded_marked = true;
                }
            }
            Err(e) => {
                tracing::warn!(card = %self.card_id, "a session step could not be persisted: {e}");
            }
        }
    }

    /// Emits the events of a step under the one global lock (`events.md` section 2): status,
    /// then notices, then the notification it raised, then (on exit) `sy:session-exited`.
    fn publish(
        &mut self,
        stepped: &Stepped,
        exited: Option<(ExitOutcome, switchyard_state::ExitSummary, (bool, bool))>,
    ) {
        let out = &stepped.out;
        let at = stepped.at;
        let mut notification: Option<(NotificationKind, String, String, bool)> = None;
        for effect in &out.effects {
            if let Effect::Notify { kind } = effect {
                notification = self.build_notification(*kind, &out.status, at);
            }
        }
        let machine_notices = out.notices_changed.then(|| self.machine.notices());
        let cause = StatusCause {
            event: stepped.event_type,
            source: cause_source(stepped.event_type),
        };
        let card_id = self.card_id.clone();
        let session_id = self.session_id.clone();
        let launch_id = self.launch_id.clone();
        self.inner.hub.publish(|p| {
            if let Some(live) = p.live(&card_id) {
                live.status = out.status.clone();
                if let Some(notices) = machine_notices {
                    live.machine_notices = notices;
                }
            }
            if out.changed {
                let seq = p.emit(|seq| {
                    CoreEvent::CardStatus(CardStatusEvent {
                        seq,
                        card_id: card_id.clone(),
                        session_id: session_id.clone(),
                        launch_id: launch_id.clone(),
                        previous_state: out.previous,
                        status: out.status.clone(),
                        cause,
                        at,
                    })
                });
                p.touch(&card_id, seq);
            }
            if out.notices_changed {
                let merged = p
                    .live(&card_id)
                    .map(|l| l.merged_notices())
                    .unwrap_or_default();
                let seq = p.emit(|seq| {
                    CoreEvent::CardNotices(CardNoticesEvent {
                        seq,
                        card_id: card_id.clone(),
                        notices: merged,
                        at,
                    })
                });
                p.touch(&card_id, seq);
            }
            if let Some((kind, title, body, shown)) = notification {
                p.emit(|seq| {
                    CoreEvent::Notification(NotificationEvent {
                        seq,
                        card_id: card_id.clone(),
                        kind,
                        title,
                        body,
                        shown_by_system: shown,
                        at,
                    })
                });
            }
            if let Some((outcome, exit, (resumable, restartable))) = exited {
                p.reset_remote_control(&card_id, at, None);
                p.emit(|seq| {
                    CoreEvent::SessionExited(SessionExitedEvent {
                        seq,
                        card_id: card_id.clone(),
                        session_id: session_id.clone(),
                        launch_id: launch_id.clone(),
                        outcome,
                        exit,
                        resumable,
                        restartable,
                    })
                });
            }
        });
        // The card entered waitingForMe: a pending Remote Control command is typed now.
        if out.status.state == SessionState::WaitingForMe {
            self.inner.remote_control_type_pending(&self.card_id);
        }
        if out.changed {
            self.last_emit_ms = at;
            self.signal_dirty = None;
        } else if out.signal_changed {
            self.signal_dirty = Some(cause);
        }
    }

    fn build_notification(
        &self,
        kind: NotificationKind,
        status: &SessionStatus,
        at: EpochMs,
    ) -> Option<(NotificationKind, String, String, bool)> {
        let settings = self.inner.settings_now();
        if !settings.notifications.is_enabled(kind) {
            return None;
        }
        let title = self
            .inner
            .db(|s| s.card_get(&self.card_id))
            .ok()
            .flatten()
            .map_or_else(|| "Switchyard".to_string(), |c| c.title);
        let body = notification_body(kind, status);
        let shown = self.inner.notifier.show(&title, &body);
        if shown && !self.inner.window_focused.load(Ordering::SeqCst) {
            lock(&self.inner.focus).last = Some((self.card_id.clone(), at));
        }
        Some((kind, title, body, shown))
    }

    // ---- adapter outputs ----------------------------------------------------------------

    fn poll_once(&mut self) {
        let at = self.inner.now();
        let outputs = self.session.poll(at);
        self.handle_outputs(outputs, at);
        self.flush_deferred(at);
    }

    fn handle_outputs(&mut self, outputs: Vec<AdapterOutput>, at: EpochMs) {
        for output in outputs {
            match output {
                AdapterOutput::Machine(event) => self.apply(at, event),
                AdapterOutput::Metadata(update) => self.apply_metadata(&update, at),
                AdapterOutput::CliSessionIdChanged { new_id } => {
                    let id = new_id.to_string();
                    let result = self
                        .inner
                        .db(|s| s.session_set_cli_session_id(&self.session_id, &id));
                    if result.is_ok() {
                        self.cli_session_id = Some(id);
                    }
                }
                AdapterOutput::Evidence(kind) => {
                    let by = match kind {
                        SessionEvidence::SessionStart => EvidenceKind::SessionStart,
                        SessionEvidence::Hook => EvidenceKind::Hook,
                        SessionEvidence::StatusLine => EvidenceKind::StatusLine,
                        SessionEvidence::Transcript => EvidenceKind::Transcript,
                    };
                    let _ = self.inner.db(|s| s.session_confirm(&self.session_id, by));
                }
                AdapterOutput::RemoteControl { active } => self.remote_control_output(active, at),
                AdapterOutput::Notice(notice) => {
                    let card_id = self.card_id.clone();
                    self.inner.hub.publish(|p| {
                        p.edit_core_notices(&card_id, at, |list| match notice {
                            AdapterNotice::TranscriptUnavailable => {
                                if !list.contains(&CardNotice::TranscriptUnavailable) {
                                    list.push(CardNotice::TranscriptUnavailable);
                                }
                            }
                            AdapterNotice::TranscriptAvailable => {
                                list.retain(|n| *n != CardNotice::TranscriptUnavailable);
                            }
                        });
                    });
                }
            }
        }
    }

    /// `RemoteControl { active }` from the adapter (`commands.md` section 4.7).
    fn remote_control_output(&mut self, active: bool, at: EpochMs) {
        let card_id = self.card_id.clone();
        self.inner.hub.publish(|p| {
            let Some(live) = p.live(&card_id) else {
                return;
            };
            let requested = live.remote_control.requested;
            let raise = !active
                && requested
                && live
                    .remote_control_since
                    .is_some_and(|since| at - since >= REMOTE_CONTROL_GRACE_MS);
            p.edit_remote_control(&card_id, at, |rc, _| {
                rc.active = active;
                // A command that is now satisfied is not typed any more.
                match (active, rc.pending) {
                    (true, Some(RemoteControlPending::Connect))
                    | (false, Some(RemoteControlPending::OpenPanel)) => rc.pending = None,
                    _ => {}
                }
            });
            p.edit_core_notices(&card_id, at, |list| {
                if active || !requested {
                    list.retain(|n| *n != CardNotice::RemoteControlInactive);
                } else if raise && !list.contains(&CardNotice::RemoteControlInactive) {
                    list.push(CardNotice::RemoteControlInactive);
                }
            });
        });
    }

    fn apply_metadata(&mut self, update: &switchyard_agent::MetadataUpdate, at: EpochMs) {
        let fx = self.meta.apply(
            update,
            at,
            &mut self.model_from_cli,
            &self.session_id,
            &self.launch_id,
            self.cli_session_id.as_deref(),
        );
        if !fx.changed && fx.cost_snapshot.is_none() {
            return;
        }
        let write_snapshot = match &fx.cost_snapshot {
            Some(snap) if snap.source == switchyard_model::CostSource::CostState => {
                self.pending_statusline_cost = None;
                Some(snap.clone())
            }
            Some(snap) => {
                let due = self
                    .last_statusline_snapshot_at
                    .is_none_or(|t| at - t >= STATUS_LINE_COST_INTERVAL_MS);
                if due {
                    self.pending_statusline_cost = None;
                    Some(snap.clone())
                } else {
                    self.pending_statusline_cost = Some(snap.clone());
                    None
                }
            }
            None => None,
        };
        let result = self.inner.db(|s| {
            s.in_transaction(|s| {
                if let Some(model) = &fx.model_changed {
                    s.session_set_model(&self.session_id, model)?;
                }
                if let Some(version) = &fx.cli_version {
                    s.session_set_cli_version(&self.session_id, version)?;
                    s.launch_set_cli_version(&self.launch_id, version)?;
                }
                if let Some(mode) = fx.observed_permission_mode {
                    s.session_set_permission_observed(&self.session_id, mode)?;
                }
                if let Some(snapshot) = &write_snapshot {
                    s.cost_snapshot_insert(snapshot)?;
                }
                Ok(())
            })
        });
        if result.is_ok()
            && let Some(snapshot) = &write_snapshot
            && snapshot.source == switchyard_model::CostSource::StatusLine
        {
            self.last_statusline_snapshot_at = Some(at);
        }
        if result.is_err() {
            tracing::warn!(card = %self.card_id, "session metadata could not be persisted");
        }
        self.meta_dirty = true;
        self.flush_meta(false);
    }

    /// Writes the held status-line cost and emits what is due: signal-only status refreshes
    /// (at most one per 15 s) and metadata (at most one per 500 ms, the last value always).
    fn flush_deferred(&mut self, at: EpochMs) {
        if self.pending_statusline_cost.as_ref().is_some()
            && self
                .last_statusline_snapshot_at
                .is_none_or(|t| at - t >= STATUS_LINE_COST_INTERVAL_MS)
        {
            self.flush_pending_cost(at);
        }
        if let Some(cause) = self.signal_dirty
            && at - self.last_emit_ms >= SIGNAL_REFRESH_MS
        {
            self.signal_dirty = None;
            self.last_emit_ms = at;
            let status = self.machine.status();
            // `schema.md` section 4: a signal-only change rewrites `status_json` at most once
            // per 15 s, counted from the last write by any path (`persist` included).
            if at - self.last_status_persist >= SIGNAL_REFRESH_MS {
                let _ = self
                    .inner
                    .db(|s| s.card_write_status(&self.card_id, &status));
                self.last_status_persist = at;
            }
            let (card_id, session_id, launch_id) = (
                self.card_id.clone(),
                self.session_id.clone(),
                self.launch_id.clone(),
            );
            self.inner.hub.publish(|p| {
                if let Some(live) = p.live(&card_id) {
                    live.status = status.clone();
                }
                let seq = p.emit(|seq| {
                    CoreEvent::CardStatus(CardStatusEvent {
                        seq,
                        card_id: card_id.clone(),
                        session_id,
                        launch_id,
                        previous_state: status.state,
                        status,
                        cause,
                        at,
                    })
                });
                p.touch(&card_id, seq);
            });
        }
        self.flush_meta(false);
    }

    fn flush_pending_cost(&mut self, at: EpochMs) {
        if let Some(snapshot) = self.pending_statusline_cost.take()
            && self.inner.db(|s| s.cost_snapshot_insert(&snapshot)).is_ok()
        {
            self.last_statusline_snapshot_at = Some(at);
        }
    }

    fn flush_meta(&mut self, force: bool) {
        if !self.meta_dirty {
            return;
        }
        let due = force
            || self
                .last_meta_emit
                .is_none_or(|t| t.elapsed() >= METADATA_EVENT_INTERVAL);
        if !due {
            return;
        }
        self.meta_dirty = false;
        self.last_meta_emit = Some(Instant::now());
        let now = self.inner.now();
        let active = self
            .inner
            .db(|s| s.active_duration_ms(&self.session_id, now))
            .unwrap_or(0);
        let metadata = from_state(
            &self.card_id,
            &self.session_id,
            Some(self.spawned_at),
            active,
            &self.meta,
        );
        lock(&self.inner.meta).insert(
            self.card_id.clone(),
            (self.session_id.clone(), self.meta.clone()),
        );
        self.inner.hub.publish(|p| {
            p.emit(|seq| CoreEvent::SessionMetadata(SessionMetadataEvent { seq, metadata }));
        });
    }
}

#[cfg(feature = "test-clock")]
impl Task {
    fn fault(&self) -> Option<crate::core::TestFault> {
        lock(&self.inner.faults).remove(&self.card_id)
    }

    /// Armed for the screen model of this launch.
    fn take_screen_fault(&mut self) {
        let mut faults = lock(&self.inner.faults);
        if matches!(
            faults.get(&self.card_id),
            Some(crate::core::TestFault::PanicInScreen)
        ) {
            faults.remove(&self.card_id);
            self.screen.fail_next_for_test();
        }
    }

    fn fault_before_ready(&self) {
        let mut faults = lock(&self.inner.faults);
        if matches!(
            faults.get(&self.card_id),
            Some(crate::core::TestFault::PanicBeforeReady)
        ) {
            faults.remove(&self.card_id);
            drop(faults);
            panic!("injected panic before ready");
        }
    }

    /// Fires on the next message the task handles.
    fn fault_on_message(&self) {
        let armed = matches!(
            lock(&self.inner.faults).get(&self.card_id),
            Some(crate::core::TestFault::PanicInHandler | crate::core::TestFault::Stall(_))
        );
        if !armed {
            return;
        }
        match self.fault() {
            Some(crate::core::TestFault::PanicInHandler) => panic!("injected panic in handler"),
            Some(crate::core::TestFault::Stall(release)) => {
                // Blocks the task thread, as a hung adapter or a stuck lock would, until the
                // test lets go (or drops the sender).
                let _ = release.recv_timeout(Duration::from_secs(120));
            }
            _ => {}
        }
    }
}
