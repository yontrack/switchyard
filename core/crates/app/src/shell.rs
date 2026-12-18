//! A card's shell (`commands.md` section 4.20, issue #37): a plain interactive shell in the
//! card's primary directory, beside the sessions and unrelated to them.
//!
//! A shell is not a session: it has no launch, no machine, no event log and no database row. It
//! lives in memory in [`Shells`], one per card, and reuses the session terminal machinery: the
//! pseudo-terminal reader and writer threads (`session::io`), the screen model, and the
//! attachment (batching, flow control, snapshot on attach). One task per shell owns the screen
//! and the attachment. Terminal input and output are never logged.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use switchyard_model::{
    ConfirmationKind, CoreError, DetachReason, ErrorCode, ErrorDetails, ShellAckRequest,
    ShellAttachRequest, ShellAttachResult, ShellCloseRequest, ShellEvent, ShellInfo,
    ShellOpenRequest, ShellResizeRequest, ShellWriteRequest,
};
use switchyard_platform::process::ExitInfo;
use switchyard_platform::pty::{PtySession, PtySize, PtySpawnSpec};
use switchyard_platform::shell as platform_shell;
use switchyard_state::{ExitSummary, SessionState};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::{oneshot, watch};

use crate::config::AgentPolicy;
use crate::core::AppCore;
use crate::error::{err, invalid, not_found};
use crate::events::{CoreEvent, FrameSink};
use crate::inner::{Inner, lock, new_id};
use crate::screen::ScreenModel;
use crate::session::attach::Attachment;
use crate::session::io::{InputRefused, OutputBudget, PtyWriter, pump_output};
use crate::session::{REPLY_TIMEOUT, pty_size};

/// How long the output is drained after the shell has exited, when a background process still
/// holds the terminal open (as for a session).
const DRAIN_GRACE: Duration = Duration::from_millis(250);

/// How long `shell_close` waits for the shell's task to record the end.
const CLOSE_WAIT: Duration = Duration::from_secs(6);

/// The registry of the running shells, by card ID, and their attachments.
#[derive(Default)]
pub(crate) struct Shells {
    map: Mutex<HashMap<String, Arc<ShellHandle>>>,
    /// Attachment ID to card ID.
    attachments: Mutex<HashMap<String, String>>,
    /// Serialises `shell_open`, so two opens of one card start one shell.
    /// Also taken by every closer, which holds it until its own write is done, so no shell is
    /// inserted for a card, worktree or app that is going away.
    opening: Arc<tokio::sync::Mutex<()>>,
    /// A quit has started: no shell opens any more.
    quitting: std::sync::atomic::AtomicBool,
    /// Test seam: `shell_open` stops here once, between its checks and the spawn.
    #[cfg(feature = "test-clock")]
    pub(crate) open_gate: Mutex<Option<(Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>)>>,
}

/// Held by a closer until the write that makes the closing final is done.
pub(crate) type OpeningGuard = tokio::sync::OwnedMutexGuard<()>;

impl Shells {
    fn get(&self, card_id: &str) -> Option<Arc<ShellHandle>> {
        lock(&self.map).get(card_id).cloned()
    }

    fn all(&self) -> Vec<Arc<ShellHandle>> {
        let mut all: Vec<_> = lock(&self.map).values().cloned().collect();
        all.sort_by(|a, b| {
            (a.info.started_at, &a.info.card_id).cmp(&(b.info.started_at, &b.info.card_id))
        });
        all
    }

    /// The cards whose shell is running a command, sorted.
    pub(crate) fn busy_card_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = self
            .all()
            .into_iter()
            .filter(|h| platform_shell::is_busy(&h.pty))
            .map(|h| h.info.card_id.clone())
            .collect();
        ids.sort();
        ids
    }
}

/// How the rest of the core reaches a shell.
pub(crate) struct ShellHandle {
    pub info: ShellInfo,
    /// The directory the shell started in.
    cwd: PathBuf,
    /// Tells apart two shells of one card, one after the other.
    uid: String,
    tx: UnboundedSender<ShellMsg>,
    pty: Arc<PtySession>,
    writer: Arc<PtyWriter>,
    /// `true` once the task has finished: the shell is gone and `sy:shell` null is emitted.
    done: watch::Receiver<bool>,
}

enum ShellMsg {
    Pty(Vec<u8>),
    PtyEof,
    ChildExited(ExitInfo),
    Resize {
        size: PtySize,
        reply: oneshot::Sender<Result<(), CoreError>>,
    },
    Attach {
        size: PtySize,
        sink: Box<dyn FrameSink>,
        reply: oneshot::Sender<Result<ShellAttachResult, CoreError>>,
    },
    Detach {
        attachment_id: String,
    },
    Ack {
        attachment_id: String,
        seq: u64,
    },
}

fn no_shell() -> CoreError {
    err(ErrorCode::NotFound, "the card has no shell")
}

impl ShellHandle {
    async fn ask<T>(
        &self,
        make: impl FnOnce(oneshot::Sender<T>) -> ShellMsg,
    ) -> Result<T, CoreError> {
        let (reply, answer) = oneshot::channel();
        self.tx.send(make(reply)).map_err(|_| no_shell())?;
        match tokio::time::timeout(REPLY_TIMEOUT, answer).await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(_)) => Err(no_shell()),
            Err(_) => Err(err(ErrorCode::Internal, "the shell did not answer in time")),
        }
    }

    /// Hangs the shell up and waits until its task has recorded the end.
    async fn close(&self) {
        let pty = Arc::clone(&self.pty);
        let closing = tokio::task::spawn_blocking(move || {
            let _ = platform_shell::close(&pty, platform_shell::SHELL_CLOSE_GRACE);
        });
        let _ = tokio::time::timeout(CLOSE_WAIT, closing).await;
        let mut done = self.done.clone();
        let _ = tokio::time::timeout(CLOSE_WAIT, done.wait_for(|d| *d)).await;
    }

    /// [`ShellHandle::close`] for a thread of the blocking pool.
    fn close_blocking(&self) {
        let _ = platform_shell::close(&self.pty, platform_shell::SHELL_CLOSE_GRACE);
        let mut done = self.done.clone();
        let _ = tokio::runtime::Handle::current()
            .block_on(tokio::time::timeout(CLOSE_WAIT, done.wait_for(|d| *d)));
    }
}

// ---- the shell commands ----------------------------------------------------------------

impl AppCore {
    /// `shells_list`: every running shell, by start time.
    pub async fn shells_list(&self) -> Result<Vec<ShellInfo>, CoreError> {
        Ok(self
            .inner
            .shells
            .all()
            .into_iter()
            .map(|h| h.info.clone())
            .collect())
    }

    /// Test seam: the next `shell_open` stops after its checks, once, signals the first
    /// notification and waits for the second. Returns `(reached, release)`.
    #[cfg(feature = "test-clock")]
    pub fn pause_next_shell_open_for_test(
        &self,
    ) -> (Arc<tokio::sync::Notify>, Arc<tokio::sync::Notify>) {
        let gate = (
            Arc::new(tokio::sync::Notify::new()),
            Arc::new(tokio::sync::Notify::new()),
        );
        *lock(&self.inner.shells.open_gate) = Some((Arc::clone(&gate.0), Arc::clone(&gate.1)));
        gate
    }

    /// `shell_open`: the card's shell, started if none is running and the card is active.
    pub async fn shell_open(&self, req: ShellOpenRequest) -> Result<ShellInfo, CoreError> {
        self.inner.shell_open_impl(req).await
    }

    /// `shell_attach`: the first frame is a snapshot of the screen model.
    pub async fn shell_attach(
        &self,
        req: ShellAttachRequest,
        on_frame: Box<dyn FrameSink>,
    ) -> Result<ShellAttachResult, CoreError> {
        let size = pty_size(u32::from(req.cols), u32::from(req.rows))?;
        let handle = self.inner.shells.get(&req.card_id).ok_or_else(no_shell)?;
        handle
            .ask(|reply| ShellMsg::Attach {
                size,
                sink: on_frame,
                reply,
            })
            .await?
    }

    /// `shell_detach`: idempotent; never closes the shell.
    pub async fn shell_detach(
        &self,
        req: switchyard_model::ShellDetachRequest,
    ) -> Result<(), CoreError> {
        let card = lock(&self.inner.shells.attachments)
            .get(&req.attachment_id)
            .cloned();
        if let Some(handle) = card.and_then(|c| self.inner.shells.get(&c)) {
            let _ = handle.tx.send(ShellMsg::Detach {
                attachment_id: req.attachment_id,
            });
        }
        Ok(())
    }

    /// `shell_ack`: `notFound` for an attachment that does not exist (any more).
    pub async fn shell_ack(&self, req: ShellAckRequest) -> Result<(), CoreError> {
        let card = lock(&self.inner.shells.attachments)
            .get(&req.attachment_id)
            .cloned()
            .ok_or_else(|| not_found("attachment"))?;
        let handle = self
            .inner
            .shells
            .get(&card)
            .ok_or_else(|| not_found("attachment"))?;
        handle
            .tx
            .send(ShellMsg::Ack {
                attachment_id: req.attachment_id,
                seq: req.seq,
            })
            .map_err(|_| not_found("attachment"))
    }

    /// `shell_write`: base64 bytes as produced by xterm.js.
    pub async fn shell_write(&self, req: ShellWriteRequest) -> Result<(), CoreError> {
        let bytes = STANDARD
            .decode(req.data.as_bytes())
            .map_err(|_| invalid("data", "not valid base64"))?;
        let handle = self.inner.shells.get(&req.card_id).ok_or_else(no_shell)?;
        handle
            .writer
            .enqueue(bytes)
            .map_err(|refused| match refused {
                InputRefused::Full => err(
                    ErrorCode::InvalidState,
                    "the shell is not reading its input",
                ),
                InputRefused::Closed => no_shell(),
            })
    }

    /// `shell_resize`.
    pub async fn shell_resize(&self, req: ShellResizeRequest) -> Result<(), CoreError> {
        let size = pty_size(u32::from(req.cols), u32::from(req.rows))?;
        let handle = self.inner.shells.get(&req.card_id).ok_or_else(no_shell)?;
        handle.ask(|reply| ShellMsg::Resize { size, reply }).await?
    }

    /// `shell_close`: resolves once the shell has ended. A busy shell asks first. No shell is
    /// not an error.
    pub async fn shell_close(&self, req: ShellCloseRequest) -> Result<(), CoreError> {
        let Some(handle) = self.inner.shells.get(&req.card_id) else {
            return Ok(());
        };
        if !req.confirmed && platform_shell::is_busy(&handle.pty) {
            return Err(CoreError {
                code: ErrorCode::ConfirmationRequired,
                message: "the shell is running a command".to_string(),
                details: Some(Box::new(ErrorDetails::Confirmation {
                    confirmation: ConfirmationKind::CloseBusyShell,
                    live_session_count: None,
                    card_ids: Some(vec![req.card_id]),
                    changed_files: None,
                    worktree_path: None,
                    token: None,
                    worktrees: None,
                })),
            });
        }
        handle.close().await;
        Ok(())
    }
}

// ---- the core's own uses ---------------------------------------------------------------

impl Inner {
    /// Whether the card's state is one of the active states (`commands.md` section 4.20).
    fn shell_state_allowed(state: SessionState) -> bool {
        matches!(
            state,
            SessionState::Starting
                | SessionState::Running
                | SessionState::NeedsPermission
                | SessionState::WaitingForMe
                | SessionState::Stuck
                | SessionState::Failed
        )
    }

    /// The card's primary directory as a launch would use it.
    fn shell_directory(&self, card_id: &str) -> Result<PathBuf, CoreError> {
        use switchyard_model::{DirectoryMode, DirectoryRole};
        let dirs = self.db(|s| s.card_directories(card_id))?;
        let primary = dirs
            .iter()
            .find(|d| d.role == DirectoryRole::Primary)
            .ok_or_else(|| invalid("directories", "noPrimaryDirectory"))?;
        let path = match primary.mode {
            DirectoryMode::InPlace => Some(PathBuf::from(&primary.path)),
            DirectoryMode::NewWorktree => {
                let worktrees = self.worktree_map()?;
                primary
                    .worktree_id
                    .as_ref()
                    .and_then(|id| worktrees.get(id))
                    .filter(|w| w.removed_at.is_none())
                    .map(|w| PathBuf::from(&w.path))
            }
        };
        path.filter(|p| p.is_dir()).ok_or_else(|| {
            err(
                ErrorCode::PathMissing,
                "the card's directory does not exist",
            )
        })
    }

    /// The program, arguments and environment of a new shell.
    fn shell_command(
        &self,
    ) -> (
        PathBuf,
        Vec<std::ffi::OsString>,
        Vec<(std::ffi::OsString, std::ffi::OsString)>,
    ) {
        let mut env = platform_shell::shell_env(&self.parent_env, &self.path_env);
        match &self.policy {
            AgentPolicy::Production => (
                platform_shell::shell_program(&self.parent_env),
                vec!["-l".into()],
                env,
            ),
            AgentPolicy::TestOnly { .. } => {
                // No startup file and no prompt of the owner's, whatever the environment says.
                env.retain(|(k, _)| k != "PS1" && k != "ENV" && k != "BASH_ENV");
                env.push(("PS1".into(), "$ ".into()));
                (
                    self.shell_program
                        .clone()
                        .unwrap_or_else(|| PathBuf::from("/bin/sh")),
                    vec!["-i".into()],
                    env,
                )
            }
        }
    }

    pub(crate) async fn shell_open_impl(
        self: &Arc<Self>,
        req: ShellOpenRequest,
    ) -> Result<ShellInfo, CoreError> {
        let size = pty_size(u32::from(req.cols), u32::from(req.rows))?;
        let _opening = Arc::clone(&self.shells.opening).lock_owned().await;
        if self
            .shells
            .quitting
            .load(std::sync::atomic::Ordering::SeqCst)
        {
            return Err(err(ErrorCode::InvalidState, "the app is quitting"));
        }
        let card = self.load_card(&req.card_id)?;
        if let Some(running) = self.shells.get(&card.id) {
            return Ok(running.info.clone());
        }
        if !Self::shell_state_allowed(self.live_state(&card)) {
            return Err(err(
                ErrorCode::InvalidState,
                "a shell opens only on a card that is working or needs you",
            ));
        }
        let cwd = self.shell_directory(&card.id)?;
        #[cfg(feature = "test-clock")]
        {
            let gate = lock(&self.shells.open_gate).take();
            if let Some((reached, release)) = gate {
                reached.notify_one();
                release.notified().await;
            }
        }
        let (program, args, env) = self.shell_command();
        let spec = PtySpawnSpec {
            program: program.clone(),
            args,
            env,
            cwd: cwd.clone(),
            size,
        };
        let pty = match tokio::task::spawn_blocking(move || switchyard_platform::pty::spawn(spec))
            .await
        {
            Ok(Ok(pty)) => Arc::new(pty),
            Ok(Err(switchyard_platform::PlatformError::DirectoryNotFound)) => {
                return Err(err(
                    ErrorCode::PathMissing,
                    "the card's directory does not exist",
                ));
            }
            _ => {
                return Err(err(
                    ErrorCode::SpawnFailed,
                    "the shell could not be started",
                ));
            }
        };
        let writer = match PtyWriter::spawn(Arc::clone(&pty)) {
            Ok(writer) => Arc::new(writer),
            Err(_) => {
                let doomed = Arc::clone(&pty);
                let _ = tokio::task::spawn_blocking(move || {
                    platform_shell::close(&doomed, Duration::from_secs(1))
                })
                .await;
                return Err(err(
                    ErrorCode::SpawnFailed,
                    "the shell could not be started",
                ));
            }
        };
        let info = ShellInfo {
            card_id: card.id.clone(),
            cwd: cwd.to_string_lossy().into_owned(),
            program: program
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            started_at: self.now(),
        };
        let (tx, rx) = unbounded_channel();
        let (done_tx, done_rx) = watch::channel(false);
        let budget = Arc::new(OutputBudget::default());
        let handle = Arc::new(ShellHandle {
            info: info.clone(),
            cwd,
            uid: new_id(),
            tx: tx.clone(),
            pty: Arc::clone(&pty),
            writer: Arc::clone(&writer),
            done: done_rx,
        });
        lock(&self.shells.map).insert(card.id.clone(), Arc::clone(&handle));
        // Announced before the task exists, so `shell: null` can never come first.
        self.hub.publish(|p| {
            p.emit(|seq| {
                CoreEvent::Shell(ShellEvent {
                    seq,
                    card_id: info.card_id.clone(),
                    shell: Some(info.clone()),
                })
            });
        });
        spawn_threads(&pty, &tx, &budget);
        tokio::spawn(run_shell(
            Arc::clone(self),
            Arc::clone(&handle),
            size,
            rx,
            budget,
            done_tx,
        ));
        tracing::debug!(card_id = %card.id, program = %info.program, "a shell started");
        Ok(info)
    }

    /// The cards whose shell is running a command.
    pub(crate) fn busy_shell_card_ids(&self) -> Vec<String> {
        self.shells.busy_card_ids()
    }

    /// Closes the shells of `card_ids`, without asking, and waits until they have ended. The
    /// guard keeps new shells out until the caller has made the change final.
    pub(crate) async fn close_shells_of(&self, card_ids: &[String]) -> OpeningGuard {
        let guard = Arc::clone(&self.shells.opening).lock_owned().await;
        let handles: Vec<_> = card_ids
            .iter()
            .filter_map(|id| self.shells.get(id))
            .collect();
        close_all(handles).await;
        guard
    }

    /// Closes every shell, in parallel, and refuses new ones from now on (a quit).
    pub(crate) async fn close_all_shells(&self) {
        self.shells
            .quitting
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let _guard = Arc::clone(&self.shells.opening).lock_owned().await;
        close_all(self.shells.all()).await;
    }

    /// Closes the shells that started in `path` (the worktree about to be removed). For a thread
    /// of the blocking pool. The guard is held until the worktree is gone and marked removed.
    pub(crate) fn close_shells_in_blocking(&self, path: &std::path::Path) -> OpeningGuard {
        let guard = Arc::clone(&self.shells.opening).blocking_lock_owned();
        let handles: Vec<_> = self
            .shells
            .all()
            .into_iter()
            .filter(|h| h.cwd == path)
            .collect();
        for handle in handles {
            handle.close_blocking();
        }
        guard
    }
}

async fn close_all(handles: Vec<Arc<ShellHandle>>) {
    let mut set = tokio::task::JoinSet::new();
    for handle in handles {
        set.spawn(async move { handle.close().await });
    }
    while set.join_next().await.is_some() {}
}

// ---- the task ---------------------------------------------------------------------------

/// The reader thread (it waits when the task is a megabyte behind) and the reaper thread.
fn spawn_threads(
    pty: &Arc<PtySession>,
    tx: &UnboundedSender<ShellMsg>,
    budget: &Arc<OutputBudget>,
) {
    if let Some(reader) = pty.take_reader() {
        let tx = tx.clone();
        let budget = Arc::clone(budget);
        let _ = std::thread::Builder::new()
            .name("shell-reader".into())
            .spawn(move || {
                pump_output(
                    reader,
                    &budget,
                    |bytes| tx.send(ShellMsg::Pty(bytes)).is_ok(),
                    || tx.is_closed(),
                );
                let _ = tx.send(ShellMsg::PtyEof);
            });
    }
    let pty = Arc::clone(pty);
    let tx = tx.clone();
    let _ = std::thread::Builder::new()
        .name("shell-reaper".into())
        .spawn(move || {
            let info = pty.wait();
            let _ = tx.send(ShellMsg::ChildExited(info));
        });
}

async fn sleep_until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(tokio::time::Instant::from_std(at)).await,
        None => std::future::pending::<()>().await,
    }
}

struct ShellTask {
    inner: Arc<Inner>,
    handle: Arc<ShellHandle>,
    budget: Arc<OutputBudget>,
    screen: ScreenModel,
    attach: Option<Attachment>,
    child_exit: Option<ExitInfo>,
    eof: bool,
    exit_deadline: Option<Instant>,
    started: Instant,
}

async fn run_shell(
    inner: Arc<Inner>,
    handle: Arc<ShellHandle>,
    size: PtySize,
    mut rx: UnboundedReceiver<ShellMsg>,
    budget: Arc<OutputBudget>,
    done: watch::Sender<bool>,
) {
    let mut task = ShellTask {
        inner,
        handle,
        budget,
        screen: ScreenModel::new(size.cols, size.rows),
        attach: None,
        child_exit: None,
        eof: false,
        exit_deadline: None,
        started: Instant::now(),
    };
    loop {
        let flush_at = task.attach.as_ref().and_then(|a| a.flush_at);
        let exit_deadline = task.exit_deadline;
        tokio::select! {
            msg = rx.recv() => match msg {
                Some(msg) => task.handle_msg(msg),
                None => break,
            },
            () = sleep_until(flush_at) => task.flush_attachment(),
            () = sleep_until(exit_deadline) => {}
        }
        if task.child_exit.is_some()
            && (task.eof || task.exit_deadline.is_some_and(|d| Instant::now() >= d))
        {
            task.finish();
            break;
        }
    }
    let _ = done.send(true);
}

impl ShellTask {
    fn handle_msg(&mut self, msg: ShellMsg) {
        match msg {
            ShellMsg::Pty(bytes) => self.on_pty(&bytes),
            ShellMsg::PtyEof => self.eof = true,
            ShellMsg::ChildExited(info) => {
                self.child_exit = Some(info);
                if !self.eof {
                    self.exit_deadline = Some(Instant::now() + DRAIN_GRACE);
                }
            }
            ShellMsg::Resize { size, reply } => {
                let _ = reply.send(self.resize(size));
            }
            ShellMsg::Attach { size, sink, reply } => {
                let _ = reply.send(self.attach(size, sink));
            }
            ShellMsg::Detach { attachment_id } => {
                if self.attach.as_ref().is_some_and(|a| a.id == attachment_id) {
                    if let Some(a) = self.attach.as_mut() {
                        a.flush();
                        a.send_detached(DetachReason::Requested);
                    }
                    self.drop_attachment();
                }
            }
            ShellMsg::Ack { attachment_id, seq } => {
                let alive = match self.attach.as_mut() {
                    Some(a) if a.id == attachment_id => a.ack(seq, &mut self.screen),
                    _ => true,
                };
                if !alive {
                    self.drop_attachment();
                }
            }
        }
    }

    fn on_pty(&mut self, bytes: &[u8]) {
        self.budget.release(bytes.len());
        // With a view attached xterm.js answers terminal queries; otherwise the core does.
        let replies = self.screen.feed(bytes, self.attach.is_none());
        for reply in replies {
            if self.handle.writer.enqueue(reply) == Err(InputRefused::Closed) {
                break;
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
            lock(&self.inner.shells.attachments).remove(&a.id);
        }
    }

    fn resize(&mut self, size: PtySize) -> Result<(), CoreError> {
        self.handle
            .pty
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
        sink: Box<dyn FrameSink>,
    ) -> Result<ShellAttachResult, CoreError> {
        if self.handle.pty.size() != size {
            self.handle
                .pty
                .resize(size)
                .map_err(|_| err(ErrorCode::Internal, "the terminal could not be resized"))?;
        }
        if self.screen.size() != (size.cols, size.rows) {
            self.screen.resize(size.cols, size.rows);
        }
        // Only now is the old view replaced: a failed resize leaves it attached.
        if let Some(mut old) = self.attach.take() {
            old.flush();
            old.send_detached(DetachReason::Replaced);
            lock(&self.inner.shells.attachments).remove(&old.id);
        }
        let id = new_id();
        let mut attachment = Attachment::new(id.clone(), sink);
        if attachment.send_snapshot(&mut self.screen) {
            lock(&self.inner.shells.attachments)
                .insert(id.clone(), self.handle.info.card_id.clone());
            self.attach = Some(attachment);
        }
        // A sink that is already gone: the attachment is dropped as if detached.
        Ok(ShellAttachResult { attachment_id: id })
    }

    /// The shell is gone and its output drained: flush, tell the view, forget it, announce it.
    fn finish(&mut self) {
        let Some(exit) = self.child_exit else {
            return;
        };
        if let Some(a) = self.attach.as_mut() {
            a.flush();
            // A view that is behind never saw the tail of the output: it gets the final screen.
            if a.is_lagging() {
                a.send_snapshot(&mut self.screen);
            }
            a.send_exited(ExitSummary {
                code: exit.code,
                signal: exit.signal,
                stop_requested_by: None,
                session_end_reason: None,
                reached_session_start: true,
                at: self.inner.now(),
            });
        }
        self.drop_attachment();
        let card_id = self.handle.info.card_id.clone();
        {
            let mut map = lock(&self.inner.shells.map);
            if map.get(&card_id).is_some_and(|h| h.uid == self.handle.uid) {
                map.remove(&card_id);
            }
        }
        self.inner.hub.publish(|p| {
            p.emit(|seq| {
                CoreEvent::Shell(ShellEvent {
                    seq,
                    card_id: card_id.clone(),
                    shell: None,
                })
            });
        });
        // The card, the program's file name, the exit and the duration: never the content.
        tracing::debug!(
            card_id = %card_id,
            program = %self.handle.info.program,
            code = ?exit.code,
            signal = ?exit.signal,
            seconds = self.started.elapsed().as_secs(),
            "a shell ended"
        );
    }
}
