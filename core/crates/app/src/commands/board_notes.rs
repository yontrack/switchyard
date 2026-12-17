//! `commands.md` section 4.19: notes on a space, and the Draft card made from one.
//!
//! A note's body is user text: never logged, never in an error message, never sent anywhere
//! except to the one-shot title run the user triggers with `board_note_start`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use switchyard_agent::TitleRequest;
use switchyard_model::{
    AgentKind, BoardNote, BoardNoteCreateRequest, BoardNoteDeleteRequest, BoardNoteMoveRequest,
    BoardNoteStartRequest, BoardNoteStartResult, BoardNoteUpdateRequest, BoardNotesListRequest,
    CoreError, DataChangeOp, DataEntity, ErrorCode, TitleSource,
};
use switchyard_platform::PlatformError;
use switchyard_state::SessionMachine;
use switchyard_store::{BoardNoteRow, NewCard, validate_note_body};

use crate::config::AgentPolicy;
use crate::core::AppCore;
use crate::error::{err, internal, invalid, not_found};
use crate::hub::Live;
use crate::inner::{Inner, change, lock, machine_config, new_id};

/// The longest fallback title, in Unicode scalar values (`commands.md` section 4.19 step 3).
const FALLBACK_TITLE_CHARS: usize = 80;

pub(crate) fn dto(row: BoardNoteRow) -> BoardNote {
    BoardNote {
        id: row.id,
        board_id: row.board_id,
        body: row.body,
        position: row.position,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }
}

/// `invalidArgument` with `field: 'body'`, `reason: 'empty'` or `'tooLong'`.
fn check_body(body: &str) -> Result<(), CoreError> {
    validate_note_body(body).map_err(|e| invalid("body", e.reason()))
}

/// The note's first line that is not blank, trimmed, cut to 80 characters with `…` replacing
/// the last one when cut. A body is never blank (the core refuses that), so there is always
/// one.
pub(crate) fn first_line_title(body: &str) -> String {
    // `\r\n`, `\r` and `\n` all end a line; control characters go, as in `parse_title`.
    let line: String = body
        .split(['\r', '\n'])
        .map(|l| {
            l.chars()
                .filter(|c| !c.is_control())
                .collect::<String>()
                .trim()
                .to_string()
        })
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    if line.chars().count() <= FALLBACK_TITLE_CHARS {
        return line.to_string();
    }
    let mut cut: String = line.chars().take(FALLBACK_TITLE_CHARS - 1).collect();
    cut.push('\u{2026}');
    cut
}

/// Holds the starting mark of a note until dropped, so every outcome (and a cancelled
/// command) clears it.
struct StartingMark<'a> {
    inner: &'a Inner,
    note_id: String,
}

impl<'a> StartingMark<'a> {
    /// `None` when the note is already starting.
    fn set(inner: &'a Inner, note_id: &str) -> Option<StartingMark<'a>> {
        lock(&inner.starting_notes)
            .insert(note_id.to_string())
            .then(|| StartingMark {
                inner,
                note_id: note_id.to_string(),
            })
    }
}

impl Drop for StartingMark<'_> {
    fn drop(&mut self) {
        lock(&self.inner.starting_notes).remove(&self.note_id);
    }
}

/// How the title run ended, for the log (never its output).
enum Outcome {
    Title(String),
    Unavailable,
    Timeout,
    Exit(Option<i32>),
    Empty,
    Failed,
}

impl Outcome {
    fn label(&self) -> String {
        match self {
            Outcome::Title(_) => "agent".into(),
            Outcome::Unavailable => "unavailable".into(),
            Outcome::Timeout => "timeout".into(),
            Outcome::Exit(Some(code)) => format!("exit {code}"),
            Outcome::Exit(None) => "exit signal".into(),
            Outcome::Empty => "empty".into(),
            Outcome::Failed => "failed".into(),
        }
    }
}

impl Inner {
    fn require_note(&self, id: &str) -> Result<BoardNoteRow, CoreError> {
        self.db(|s| s.board_note_get(id))?
            .ok_or_else(|| not_found("note"))
    }

    /// Runs `f` (a check and a write, no `await`) while the note is not starting, with the
    /// starting marks locked throughout: a start cannot set its mark between the check and the
    /// write. The starting check comes first, so the result never depends on the request's
    /// other fields.
    fn unless_starting<T>(
        &self,
        id: &str,
        f: impl FnOnce() -> Result<T, CoreError>,
    ) -> Result<T, CoreError> {
        let marks = lock(&self.starting_notes);
        if marks.contains(id) {
            return Err(err(ErrorCode::InvalidState, "the note is being started"));
        }
        let out = f();
        drop(marks);
        out
    }

    fn board_notes_changed(&self, board_id: &str) {
        self.data_changed(vec![change(
            DataEntity::BoardNotes,
            &[board_id],
            DataChangeOp::Upsert,
        )]);
    }

    /// Step 2 of `board_note_start`: the one-shot title run. Every way it cannot give a title
    /// is an [`Outcome`] the caller turns into the first-line fallback.
    async fn run_title(self: &Arc<Self>, board_id: &str, body: &str) -> Outcome {
        let probe = self.probe_agent(AgentKind::ClaudeCode, None).await;
        if probe.program.is_none() {
            return Outcome::Unavailable;
        }
        let claude_config_dir = match self.resolve_profile_dir(board_id) {
            Ok(dir) => dir,
            Err(_) => return Outcome::Failed,
        };
        if let Some(dir) = &claude_config_dir
            && self.check_profile_dir(dir).is_err()
        {
            return Outcome::Failed;
        }
        let Ok(cwd) = self.data.create_title_run_dir() else {
            return Outcome::Failed;
        };
        let request = TitleRequest {
            text: body.to_string(),
            cwd,
            base_env: switchyard_platform::env::child_env(&self.parent_env, &self.path_env),
            claude_config_dir: claude_config_dir.map(PathBuf::from),
        };
        let mut spec = match self.claude.build_title_run(&request, &probe) {
            Some(Ok(spec)) => spec,
            None => return Outcome::Unavailable,
            Some(Err(_)) => return Outcome::Failed,
        };
        // The policy of tests: only the fake may run.
        if let AgentPolicy::TestOnly { fake_cli } = &self.policy {
            let allowed = std::fs::canonicalize(fake_cli).unwrap_or_else(|_| fake_cli.clone());
            if std::fs::canonicalize(&spec.program).ok().as_deref() != Some(allowed.as_path()) {
                return Outcome::Unavailable;
            }
        }
        if let Some(timeout) = *lock(&self.title_timeout_override) {
            spec.timeout = timeout;
        }
        let claude = Arc::clone(&self.claude);
        let running = Arc::clone(&self.title_runs);
        let ran = tokio::task::spawn_blocking(move || {
            let out = switchyard_platform::process::run_capture_with_stdin(
                &spec.program,
                &spec.args,
                &spec.env,
                Some(&spec.cwd),
                &spec.stdin,
                spec.timeout,
                Some(&running),
            );
            match out {
                Ok(out) if out.exit.success() => match claude.parse_title(&out.stdout) {
                    Some(title) => Outcome::Title(title),
                    None => Outcome::Empty,
                },
                Ok(out) => Outcome::Exit(out.exit.code),
                Err(PlatformError::Timeout(_)) => Outcome::Timeout,
                Err(_) => Outcome::Failed,
            }
        })
        .await;
        ran.unwrap_or(Outcome::Failed)
    }
}

impl AppCore {
    /// `board_notes_list`: by position. An archived space is listed too.
    pub async fn board_notes_list(
        &self,
        req: BoardNotesListRequest,
    ) -> Result<Vec<BoardNote>, CoreError> {
        let rows = self.inner.db(|s| s.board_notes_list(&req.board_id))?;
        Ok(rows.into_iter().map(dto).collect())
    }

    /// `board_note_create`: at `toIndex` (default 0, the top). Refused (`notFound`) on an
    /// archived space.
    pub async fn board_note_create(
        &self,
        req: BoardNoteCreateRequest,
    ) -> Result<BoardNote, CoreError> {
        let inner = &self.inner;
        check_body(&req.body)?;
        let row = inner.db(|s| {
            s.board_note_create(
                &new_id(),
                &req.board_id,
                &req.body,
                req.to_index,
                inner.now(),
            )
        })?;
        inner.board_notes_changed(&row.board_id);
        Ok(dto(row))
    }

    /// `board_note_update`: `updatedAt` moves only when the body differs; an identical body
    /// changes nothing and emits nothing. `invalidState` while the note is starting.
    pub async fn board_note_update(
        &self,
        req: BoardNoteUpdateRequest,
    ) -> Result<BoardNote, CoreError> {
        let inner = &self.inner;
        let (row, changed) = inner.unless_starting(&req.note_id, || {
            check_body(&req.body)?;
            inner.db(|s| s.board_note_update(&req.note_id, &req.body, inner.now()))
        })?;
        if changed {
            inner.board_notes_changed(&row.board_id);
        }
        Ok(dto(row))
    }

    /// `board_note_delete`: renumbers the rest. `invalidState` while the note is starting.
    pub async fn board_note_delete(&self, req: BoardNoteDeleteRequest) -> Result<(), CoreError> {
        let inner = &self.inner;
        let board_id = inner.unless_starting(&req.note_id, || {
            inner.db(|s| s.board_note_delete(&req.note_id))
        })?;
        inner.board_notes_changed(&board_id);
        Ok(())
    }

    /// `board_note_move`: allowed while the note is starting. Returns the space's notes.
    pub async fn board_note_move(
        &self,
        req: BoardNoteMoveRequest,
    ) -> Result<Vec<BoardNote>, CoreError> {
        let inner = &self.inner;
        let rows = inner.db(|s| s.board_note_move(&req.note_id, req.to_index))?;
        if let Some(first) = rows.first() {
            inner.board_notes_changed(&first.board_id);
        }
        Ok(rows.into_iter().map(dto).collect())
    }

    /// `board_note_start`: a Draft card from the note, titled by a one-shot Haiku run, or by
    /// the note's first line when the run fails.
    pub async fn board_note_start(
        &self,
        req: BoardNoteStartRequest,
    ) -> Result<BoardNoteStartResult, CoreError> {
        let inner = &self.inner;
        let note = inner.require_note(&req.note_id)?;
        let archived = inner
            .db(|s| s.board_get(&note.board_id))?
            .is_none_or(|b| b.archived_at.is_some());
        if archived {
            return Err(not_found("note"));
        }
        // (1) the starting mark, cleared by `Drop` in every outcome.
        let Some(_mark) = StartingMark::set(inner, &note.id) else {
            return Err(err(
                ErrorCode::InvalidState,
                "the note is already being started",
            ));
        };

        // (2) and (3) the title.
        let started = Instant::now();
        let outcome = inner.run_title(&note.board_id, &note.body).await;
        let elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        tracing::info!(
            note = %note.id,
            outcome = %outcome.label(),
            elapsed_ms,
            "note title run finished"
        );
        let (title, title_source) = match outcome {
            Outcome::Title(title) => (title, TitleSource::Agent),
            _ => (first_line_title(&note.body), TitleSource::FirstLine),
        };

        // (4) one transaction: the card, then the note is gone. The body is re-read there.
        let settings = inner.settings_now();
        let board = inner
            .db(|s| s.board_get(&note.board_id))?
            .filter(|b| b.archived_at.is_none())
            .ok_or_else(|| not_found("note"))?;
        let repository_ids: Vec<String> = board
            .repositories
            .iter()
            .filter(|r| r.primary)
            .map(|r| r.id.clone())
            .collect();
        let now = inner.now();
        let id = new_id();
        let machine = SessionMachine::new_draft(now, machine_config(&settings));
        let new = NewCard {
            id: id.clone(),
            board_id: note.board_id.clone(),
            title,
            draft_prompt: String::new(),
            color: None,
            agent: AgentKind::ClaudeCode,
            model: settings.default_model.clone(),
            permission_mode: settings.default_permission_mode,
            generic_command: None,
            status: machine.status(),
            remote_control: settings.default_remote_control,
            now,
        };
        let ctx = inner.read_ctx_warm().await;
        let card = inner.db(|s| s.board_note_start_commit(&note.id, &new, &repository_ids))?;
        inner
            .hub
            .insert(&id, Live::new(machine.status(), card.remote_control));
        lock(&inner.machines).insert(id.clone(), machine);

        // (5) the events.
        inner.data_changed(vec![
            change(DataEntity::Card, &[&id], DataChangeOp::Upsert),
            change(DataEntity::Board, &[&note.board_id], DataChangeOp::Upsert),
            change(
                DataEntity::BoardNotes,
                &[&note.board_id],
                DataChangeOp::Upsert,
            ),
        ]);
        let summary = inner
            .summaries(&ctx, vec![card])?
            .pop()
            .ok_or_else(|| internal("card summary missing"))?;
        Ok(BoardNoteStartResult {
            card: summary,
            title_source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::first_line_title;

    #[test]
    fn the_fallback_title_is_the_first_non_blank_line_trimmed() {
        assert_eq!(
            first_line_title("\n  \n  Fix the bug  \nmore"),
            "Fix the bug"
        );
        assert_eq!(first_line_title("single"), "single");
    }

    #[test]
    fn the_fallback_title_splits_on_every_line_ending_and_drops_control_characters() {
        assert_eq!(first_line_title("\r\n\r\nFirst\r\nSecond"), "First");
        assert_eq!(first_line_title("\r\rFirst\rSecond"), "First");
        assert_eq!(first_line_title("\n\u{1b}[0m\n Fi\trst\u{7} \nx"), "[0m");
        assert_eq!(first_line_title("\u{1}\u{2}\nreal"), "real");
    }

    #[test]
    fn a_long_first_line_is_cut_at_80_characters_with_an_ellipsis() {
        let exactly = "a".repeat(80);
        assert_eq!(first_line_title(&exactly), exactly);
        let cut = first_line_title(&"é".repeat(81));
        assert_eq!(cut.chars().count(), 80);
        assert!(cut.ends_with('\u{2026}'));
        assert_eq!(&cut[..cut.len() - '\u{2026}'.len_utf8()], "é".repeat(79));
    }
}
