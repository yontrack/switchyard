//! Sessions, the terminal view, worktrees and quit (`commands.md` sections 4.1, 4.7 to 4.9).

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use switchyard_model::{
    AppQuitRequest, CardDirectory, CardOpenTerminalRequest, ConfirmationKind, CoreError,
    DirectoryInfo, DirectoryInspectRequest, DirectoryMode, DirectoryRole, ErrorCode, ErrorDetails,
    SessionHistoryRequest, SessionMetadata, SessionMetadataRequest, SessionRecord,
    SessionResizeRequest, SessionResumeRequest, SessionStartRequest, SessionStartResult,
    SessionStopRequest, SessionWriteRequest, TerminalAckRequest, TerminalAttachRequest,
    TerminalAttachResult, TerminalDetachRequest, WorktreeCreateRequest, WorktreeInfo,
    WorktreeListRequest, WorktreeRemoveRequest, WorktreeStatus, WorktreeStatusRequest,
    WorktreesRemoveRequest, WorktreesRemoveResult,
};
use switchyard_state::StopRequester;

use crate::core::AppCore;
use crate::error::{err, internal, invalid, not_found};
use crate::events::FrameSink;
use crate::inner::lock;
use crate::session::io::InputRefused;
use crate::session::{SessionMsg, meta, pty_size};

impl AppCore {
    /// `app_quit`: with live sessions and `confirmed` false, `confirmationRequired`
    /// (`quitWithLiveSessions`); otherwise stops every session as `appQuit`, waits up to 6 s,
    /// and returns. The Tauri wrapper then exits the process.
    pub async fn app_quit(&self, req: AppQuitRequest) -> Result<(), CoreError> {
        let ids = self.inner.live_card_ids();
        let busy = self.inner.busy_shell_card_ids();
        if (!ids.is_empty() || !busy.is_empty()) && !req.confirmed {
            // The cards with a live session, then those with a busy shell and no live session.
            let mut card_ids = ids.clone();
            card_ids.extend(busy.into_iter().filter(|id| !ids.contains(id)));
            return Err(CoreError {
                code: ErrorCode::ConfirmationRequired,
                message: "live sessions or running shell commands would be stopped".to_string(),
                details: Some(Box::new(ErrorDetails::Confirmation {
                    confirmation: ConfirmationKind::QuitWithLiveSessions,
                    live_session_count: Some(u32::try_from(ids.len()).unwrap_or(u32::MAX)),
                    card_ids: Some(card_ids),
                    changed_files: None,
                    worktree_path: None,
                    token: None,
                    worktrees: None,
                })),
            });
        }
        // A space note's title run is in its own process group: nothing else would end it.
        self.inner.title_runs.kill_all();
        // The shells close in parallel with the sessions, within the same 6 s.
        tokio::join!(
            self.inner.stop_all(StopRequester::AppQuit),
            self.inner.close_all_shells()
        );
        Ok(())
    }

    // ---- sessions -----------------------------------------------------------------------

    /// `session_start`.
    pub async fn session_start(
        &self,
        req: SessionStartRequest,
    ) -> Result<SessionStartResult, CoreError> {
        self.inner.session_start_impl(req).await
    }

    /// `session_resume`.
    pub async fn session_resume(
        &self,
        req: SessionResumeRequest,
    ) -> Result<SessionStartResult, CoreError> {
        self.inner.session_resume_impl(req).await
    }

    /// `session_stop`: resolves once the stop signal is sent.
    pub async fn session_stop(&self, req: SessionStopRequest) -> Result<(), CoreError> {
        self.inner
            .stop_impl(&req.card_id, StopRequester::User)
            .await
    }

    /// `session_write`: base64 bytes as produced by xterm.js.
    pub async fn session_write(&self, req: SessionWriteRequest) -> Result<(), CoreError> {
        let bytes = STANDARD
            .decode(req.data.as_bytes())
            .map_err(|_| invalid("data", "not valid base64"))?;
        let handle = self.inner.session_handle(&req.card_id)?;
        // Not through the session task: a write to a child that does not read would block it.
        let writer = handle
            .writer
            .get()
            .ok_or_else(|| err(ErrorCode::InvalidState, "the process is still starting"))?;
        writer.enqueue(bytes).map_err(|refused| match refused {
            InputRefused::Full => err(
                ErrorCode::InvalidState,
                "the process is not reading its input",
            ),
            InputRefused::Closed => err(ErrorCode::SessionNotLive, "the card has no live process"),
        })?;
        // The task learns of the input, once at a time however fast the keys come.
        if !handle.input_seen.swap(true, Ordering::SeqCst) {
            let _ = handle.tx.send(SessionMsg::InputSeen);
        }
        Ok(())
    }

    /// `session_resize`.
    pub async fn session_resize(&self, req: SessionResizeRequest) -> Result<(), CoreError> {
        let size = pty_size(req.cols, req.rows)?;
        let handle = self.inner.session_handle(&req.card_id)?;
        handle
            .ask(|reply| SessionMsg::Resize { size, reply })
            .await?
    }

    /// `session_metadata`: null if the card never started.
    pub async fn session_metadata(
        &self,
        req: SessionMetadataRequest,
    ) -> Result<Option<SessionMetadata>, CoreError> {
        let inner = &self.inner;
        let card = inner
            .db(|s| s.card_get(&req.card_id))?
            .ok_or_else(|| not_found("card"))?;
        let Some(session_id) = card.current_session_id else {
            return Ok(None);
        };
        let now = inner.now();
        let live = lock(&inner.meta)
            .get(&req.card_id)
            .filter(|(sid, _)| *sid == session_id)
            .map(|(_, state)| state.clone());
        inner.db(|s| {
            let Some(session) = s.session_get(&session_id)? else {
                return Ok(None);
            };
            Ok(Some(match &live {
                Some(state) => {
                    let started = s
                        .launches(&session_id)?
                        .iter()
                        .map(|l| l.record.spawned_at)
                        .min();
                    let active = s.active_duration_ms(&session_id, now)?;
                    meta::from_state(&req.card_id, &session_id, started, active, state)
                }
                None => meta::from_database(s, &session, now)?,
            }))
        })
    }

    /// `session_history`: newest first.
    pub async fn session_history(
        &self,
        req: SessionHistoryRequest,
    ) -> Result<Vec<SessionRecord>, CoreError> {
        self.inner.db(|s| {
            if s.card_get(&req.card_id)?.is_none() {
                return Err(switchyard_store::StoreError::NotFound("card"));
            }
            s.session_history(&req.card_id)
        })
    }

    // ---- terminal -----------------------------------------------------------------------

    /// `terminal_attach`: the first frame is a snapshot of the screen model.
    pub async fn terminal_attach(
        &self,
        req: TerminalAttachRequest,
        on_frame: Box<dyn FrameSink>,
    ) -> Result<TerminalAttachResult, CoreError> {
        let size = pty_size(req.cols, req.rows)?;
        let handle = self.inner.session_handle(&req.card_id)?;
        handle
            .ask(|reply| SessionMsg::Attach {
                size,
                sink: on_frame,
                reply,
            })
            .await?
    }

    /// `terminal_detach`: idempotent; never stops the session.
    pub async fn terminal_detach(&self, req: TerminalDetachRequest) -> Result<(), CoreError> {
        let card = lock(&self.inner.attachments)
            .get(&req.attachment_id)
            .cloned();
        if let Some(card_id) = card
            && let Ok(handle) = self.inner.session_handle(&card_id)
        {
            let _ = handle.tx.send(SessionMsg::Detach {
                attachment_id: req.attachment_id,
            });
        }
        Ok(())
    }

    /// `terminal_ack`: `notFound` for an attachment that does not exist (any more).
    pub async fn terminal_ack(&self, req: TerminalAckRequest) -> Result<(), CoreError> {
        let card = lock(&self.inner.attachments)
            .get(&req.attachment_id)
            .cloned()
            .ok_or_else(|| not_found("attachment"))?;
        let handle = self
            .inner
            .session_handle(&card)
            .map_err(|_| not_found("attachment"))?;
        handle
            .tx
            .send(SessionMsg::Ack {
                attachment_id: req.attachment_id,
                seq: req.seq,
            })
            .map_err(|_| not_found("attachment"))
    }

    // ---- repositories and worktrees -----------------------------------------------------

    /// `directory_inspect`.
    pub async fn directory_inspect(
        &self,
        req: DirectoryInspectRequest,
    ) -> Result<DirectoryInfo, CoreError> {
        self.inner.directory_inspect_impl(req.path).await
    }

    /// `worktree_list`.
    pub async fn worktree_list(
        &self,
        req: WorktreeListRequest,
    ) -> Result<Vec<WorktreeInfo>, CoreError> {
        self.inner.worktree_list_impl(&req)
    }

    /// `worktree_status`.
    pub async fn worktree_status(
        &self,
        req: WorktreeStatusRequest,
    ) -> Result<WorktreeStatus, CoreError> {
        self.inner.worktree_status_impl(req.worktree_id).await
    }

    /// `worktree_create`: a new worktree, or the recreation of a removed one at the same path.
    pub async fn worktree_create(
        &self,
        req: WorktreeCreateRequest,
    ) -> Result<CardDirectory, CoreError> {
        self.inner.worktree_create_impl(req).await
    }

    /// `worktree_remove`: the single-use confirmation-token protocol.
    pub async fn worktree_remove(&self, req: WorktreeRemoveRequest) -> Result<(), CoreError> {
        self.inner.worktree_remove_impl(req).await
    }

    /// `worktrees_remove` (issue #17): the worktrees of a card, a column or a board, with two
    /// single-use confirmation steps bound to the scope.
    pub async fn worktrees_remove(
        &self,
        req: WorktreesRemoveRequest,
    ) -> Result<WorktreesRemoveResult, CoreError> {
        self.inner.worktrees_remove_impl(req).await
    }

    /// `card_open_terminal`: the card's primary directory in the terminal application of the
    /// settings. A `newWorktree` directory opens only once its worktree exists and is not
    /// removed; the repository is never opened in its place. The path is never logged.
    pub async fn card_open_terminal(&self, req: CardOpenTerminalRequest) -> Result<(), CoreError> {
        let inner = &self.inner;
        inner
            .db(|s| s.card_get(&req.card_id))?
            .ok_or_else(|| not_found("card"))?;
        let dirs = inner.db(|s| s.card_directories(&req.card_id))?;
        let worktrees = inner.worktree_map()?;
        let path = dirs
            .iter()
            .find(|d| d.role == DirectoryRole::Primary)
            .and_then(|d| match d.mode {
                DirectoryMode::InPlace => Some(PathBuf::from(&d.path)),
                DirectoryMode::NewWorktree => d
                    .worktree_id
                    .as_ref()
                    .and_then(|id| worktrees.get(id))
                    .filter(|w| w.removed_at.is_none())
                    .map(|w| PathBuf::from(&w.path)),
            })
            .filter(|p| p.is_dir())
            .ok_or_else(|| {
                err(
                    ErrorCode::PathMissing,
                    "the card's directory does not exist",
                )
            })?;
        let app = inner.settings_now().terminal_app_or_default().to_string();
        let dialogs = Arc::clone(&inner.dialogs);
        let opened = tokio::task::spawn_blocking(move || dialogs.open_in_terminal(&app, &path))
            .await
            .map_err(|_| internal("opening the terminal failed"))?;
        if opened {
            Ok(())
        } else {
            tracing::warn!(
                code = "openFailed",
                "a directory could not be opened in the terminal"
            );
            Err(err(
                ErrorCode::OpenFailed,
                "the terminal could not be opened",
            ))
        }
    }
}
