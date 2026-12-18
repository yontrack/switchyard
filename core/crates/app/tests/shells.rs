//! A shell in a card's worktree (`commands.md` section 4.20, issue #37), against a real
//! `/bin/sh` in a real pseudo-terminal. The test-mode shell is `sh -i` with `PS1='$ '`, so no
//! test depends on the developer's shell or dotfiles.
#![cfg(unix)]

mod common;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use common::*;
use switchyard_app::{AppCore, CoreEvent};
use switchyard_model::*;
use switchyard_state::SessionState;

fn open_req(card: &str) -> ShellOpenRequest {
    ShellOpenRequest {
        card_id: card.into(),
        cols: 100,
        rows: 30,
    }
}

fn attach_req(card: &str) -> ShellAttachRequest {
    ShellAttachRequest {
        card_id: card.into(),
        cols: 100,
        rows: 30,
    }
}

fn write_req(card: &str, text: &str) -> ShellWriteRequest {
    ShellWriteRequest {
        card_id: card.into(),
        data: STANDARD.encode(text.as_bytes()),
    }
}

fn close_req(card: &str, confirmed: bool) -> ShellCloseRequest {
    ShellCloseRequest {
        card_id: card.into(),
        confirmed,
    }
}

fn code<T: std::fmt::Debug>(r: Result<T, CoreError>) -> ErrorCode {
    r.unwrap_err().code
}

/// A card whose session is live (`starting`), the active state a shell opens in.
async fn live_card(h: &Harness, name: &str) -> CardDetail {
    let board = h.board().await;
    let card = h.card(&board, name).await;
    h.start(&card.id).await;
    card
}

/// Stops the session and waits until the card has `ended`.
async fn end_session(h: &Harness, card_id: &str) {
    h.core()
        .session_stop(SessionStopRequest {
            card_id: card_id.into(),
        })
        .await
        .unwrap();
    h.events.wait_state(card_id, SessionState::Ended).await;
}

fn shell_events(h: &Harness, card_id: &str) -> Vec<Option<ShellInfo>> {
    h.events
        .all()
        .into_iter()
        .filter_map(|e| match e {
            CoreEvent::Shell(s) if s.card_id == card_id => Some(s.shell),
            _ => None,
        })
        .collect()
}

async fn wait_shell_gone(h: &Harness, card_id: &str) {
    h.events
        .wait_for(|e| matches!(e, CoreEvent::Shell(s) if s.card_id == card_id && s.shell.is_none()))
        .await;
    assert!(
        h.core()
            .shells_list()
            .await
            .unwrap()
            .iter()
            .all(|s| s.card_id != card_id)
    );
}

/// The number after `mypid:` and before the next colon. The echo of the typed line has `$$`
/// there, not digits, so only the child's own output matches.
fn child_pid(text: &str) -> Option<u32> {
    text.split("mypid:").skip(1).find_map(|rest| {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        (rest[digits.len()..].starts_with(':'))
            .then(|| digits.parse().ok())
            .flatten()
    })
}

/// Waits until the core sees a shell running a command. Only exact with no live session, as
/// the quit gate counts live sessions too.
async fn wait_busy(h: &Harness, n: usize) {
    let deadline = tokio::time::Instant::now() + WAIT;
    while h.core().quit_blocker_count() != n {
        assert!(
            tokio::time::Instant::now() < deadline,
            "no shell became busy"
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shell_opens_in_an_active_state_once_and_changes_nothing_else() {
    let h = Harness::new().await;
    let core = h.core();
    let card = live_card(&h, "shell").await;
    let before = core
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();

    let info = core.shell_open(open_req(&card.id)).await.unwrap();
    let started = h
        .events
        .wait_for(|e| matches!(e, CoreEvent::Shell(s) if s.shell.is_some()))
        .await;
    let CoreEvent::Shell(started) = started else {
        unreachable!()
    };
    assert_eq!(info.card_id, card.id);
    assert_eq!(info.cwd, h.work.to_string_lossy());
    assert_eq!(info.program, "sh");
    // One shell per card: the second open returns the same shell and announces nothing.
    assert_eq!(core.shell_open(open_req(&card.id)).await.unwrap(), info);
    assert_eq!(core.shells_list().await.unwrap(), vec![info.clone()]);
    assert_eq!(shell_events(&h, &card.id), vec![Some(info.clone())]);

    // Input, resize and the end touch neither the card nor the event stream of cards.
    core.shell_write(write_req(&card.id, "echo hi\n"))
        .await
        .unwrap();
    core.shell_resize(ShellResizeRequest {
        card_id: card.id.clone(),
        cols: 120,
        rows: 40,
    })
    .await
    .unwrap();
    assert_eq!(
        code(
            core.shell_resize(ShellResizeRequest {
                card_id: card.id.clone(),
                cols: 0,
                rows: 40,
            })
            .await
        ),
        ErrorCode::InvalidArgument
    );
    core.shell_close(close_req(&card.id, false)).await.unwrap();
    wait_shell_gone(&h, &card.id).await;
    assert_eq!(shell_events(&h, &card.id).len(), 2);

    let after = core
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    assert_eq!(before.status, after.status);
    assert_eq!(before.updated_at, after.updated_at);
    assert_eq!(before.notices, after.notices);
    // Nothing but `sy:shell` came after the shell started: no status, notice, data change.
    let later: Vec<&'static str> = h
        .events
        .all()
        .iter()
        .filter(|e| !matches!(e, CoreEvent::Shell(_)))
        .filter(|e| match e {
            CoreEvent::CardStatus(x) => x.seq > started.seq,
            CoreEvent::CardNotices(x) => x.seq > started.seq,
            CoreEvent::CardRemoteControl(x) => x.seq > started.seq,
            CoreEvent::SessionMetadata(x) => x.seq > started.seq,
            CoreEvent::SessionExited(x) => x.seq > started.seq,
            CoreEvent::Notification(x) => x.seq > started.seq,
            CoreEvent::DataChanged(x) => x.seq > started.seq,
            CoreEvent::QuitRequested(x) => x.seq > started.seq,
            CoreEvent::FocusCard(x) => x.seq > started.seq,
            CoreEvent::KeepAwake(x) => x.seq > started.seq,
            CoreEvent::Shell(_) => false,
        })
        .map(CoreEvent::name)
        .collect();
    assert!(later.is_empty(), "a shell caused {later:?}");
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn opening_is_refused_outside_the_active_states_and_for_bad_cards() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let draft = h.card(&board, "draft").await;
    assert_eq!(
        code(core.shell_open(open_req(&draft.id)).await),
        ErrorCode::InvalidState
    );
    assert_eq!(
        code(core.shell_open(open_req("nope")).await),
        ErrorCode::NotFound
    );
    // Sizes are checked as for a session.
    let zero = ShellOpenRequest {
        card_id: draft.id.clone(),
        cols: 0,
        rows: 10,
    };
    assert_eq!(
        code(core.shell_open(zero).await),
        ErrorCode::InvalidArgument
    );

    // Ended: refused, unless a shell is already running (it outlives the session).
    let other = tempfile::tempdir().unwrap();
    let card = h.card_in(&board, "ended", other.path()).await;
    h.start(&card.id).await;
    let info = core.shell_open(open_req(&card.id)).await.unwrap();
    end_session(&h, &card.id).await;
    assert_eq!(
        core.shell_open(open_req(&card.id)).await.unwrap(),
        info,
        "a running shell is shown in any state"
    );
    // The session ending left the shell running; close it, then the state refuses a new one.
    core.shell_close(close_req(&card.id, false)).await.unwrap();
    wait_shell_gone(&h, &card.id).await;
    assert_eq!(
        code(core.shell_open(open_req(&card.id)).await),
        ErrorCode::InvalidState
    );

    // An archived card is not found; a directory that is gone is `pathMissing`.
    let gone_dir = h.tmp.path().join("gone");
    std::fs::create_dir_all(&gone_dir).unwrap();
    let gone = h.card_in(&board, "gone", &gone_dir).await;
    h.start(&gone.id).await;
    std::fs::remove_dir_all(&gone_dir).unwrap();
    assert_eq!(
        code(core.shell_open(open_req(&gone.id)).await),
        ErrorCode::PathMissing
    );
    assert!(core.shells_list().await.unwrap().is_empty());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn attach_gives_a_snapshot_then_the_output_of_what_was_typed() {
    let h = Harness::new().await;
    let core = h.core();
    let card = live_card(&h, "attach").await;
    assert_eq!(
        code(
            core.shell_attach(attach_req(&card.id), FrameLog::default().sink())
                .await
        ),
        ErrorCode::NotFound,
        "no shell yet"
    );
    assert_eq!(
        code(core.shell_write(write_req(&card.id, "x")).await),
        ErrorCode::NotFound
    );
    core.shell_open(open_req(&card.id)).await.unwrap();

    let log = FrameLog::default();
    let attached = core
        .shell_attach(attach_req(&card.id), log.sink())
        .await
        .unwrap();
    assert!(!attached.attachment_id.is_empty());
    assert!(matches!(
        log.frames()[0],
        TerminalFrame::Snapshot {
            seq: 1,
            cols: 100,
            rows: 30,
            ..
        }
    ));
    core.shell_write(write_req(&card.id, "echo shell-$((20+22))\n"))
        .await
        .unwrap();
    log.wait_for(|_| log.output_text().contains("shell-42"))
        .await;
    let seqs: Vec<u64> = log
        .frames()
        .iter()
        .map(|f| match f {
            TerminalFrame::Snapshot { seq, .. }
            | TerminalFrame::Output { seq, .. }
            | TerminalFrame::Resized { seq, .. }
            | TerminalFrame::Exited { seq, .. }
            | TerminalFrame::Detached { seq, .. } => *seq,
        })
        .collect();
    assert_eq!(seqs, (1..=seqs.len() as u64).collect::<Vec<_>>());

    // Acknowledgements: known attachments pass, unknown ones are `notFound`; a session's
    // attachment ID is not a shell's.
    core.shell_ack(ShellAckRequest {
        attachment_id: attached.attachment_id.clone(),
        seq: *seqs.last().unwrap(),
    })
    .await
    .unwrap();
    assert_eq!(
        code(
            core.shell_ack(ShellAckRequest {
                attachment_id: "nope".into(),
                seq: 1
            })
            .await
        ),
        ErrorCode::NotFound
    );

    // A new attachment replaces the old one, which is told so; it gets a snapshot of the screen.
    let second = FrameLog::default();
    core.shell_attach(attach_req(&card.id), second.sink())
        .await
        .unwrap();
    log.wait_for(|f| {
        matches!(
            f.last(),
            Some(TerminalFrame::Detached {
                reason: DetachReason::Replaced,
                ..
            })
        )
    })
    .await;
    assert!(terminal_text(&second).contains("shell-42"));

    // Detach is idempotent and never closes the shell.
    let id = ShellDetachRequest {
        attachment_id: attached.attachment_id,
    };
    core.shell_detach(id.clone()).await.unwrap();
    core.shell_detach(id).await.unwrap();
    assert_eq!(core.shells_list().await.unwrap().len(), 1);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn exit_ends_the_shell_with_an_exited_frame_and_an_event() {
    let h = Harness::new().await;
    let core = h.core();
    let card = live_card(&h, "exit").await;
    core.shell_open(open_req(&card.id)).await.unwrap();
    let log = FrameLog::default();
    core.shell_attach(attach_req(&card.id), log.sink())
        .await
        .unwrap();
    core.shell_write(write_req(&card.id, "exit 7\n"))
        .await
        .unwrap();
    log.wait_for(|f| matches!(f.last(), Some(TerminalFrame::Exited { .. })))
        .await;
    let Some(TerminalFrame::Exited { exit, .. }) = log.frames().last().cloned() else {
        unreachable!()
    };
    assert_eq!(exit.code, Some(7));
    assert_eq!(exit.signal, None);
    assert_eq!(exit.stop_requested_by, None);
    assert_eq!(exit.session_end_reason, None);
    assert!(exit.reached_session_start);
    wait_shell_gone(&h, &card.id).await;
    assert_eq!(
        code(core.shell_write(write_req(&card.id, "x")).await),
        ErrorCode::NotFound
    );
    // Closing a card with no shell is not an error; a new shell can be opened in an active state.
    core.shell_close(close_req(&card.id, false)).await.unwrap();
    core.shell_open(open_req(&card.id)).await.unwrap();
    assert_eq!(core.shells_list().await.unwrap().len(), 1);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_asks_only_when_a_command_is_running() {
    let h = Harness::new().await;
    let core = h.core();
    let card = live_card(&h, "busy").await;
    core.shell_open(open_req(&card.id)).await.unwrap();
    end_session(&h, &card.id).await;
    // Idle: no command runs, so nothing would be asked.
    assert_eq!(core.quit_blocker_count(), 0);
    core.shell_write(write_req(&card.id, "sleep 300\n"))
        .await
        .unwrap();
    wait_busy(&h, 1).await;
    let asked = core
        .shell_close(close_req(&card.id, false))
        .await
        .unwrap_err();
    let Some(ErrorDetails::Confirmation {
        confirmation,
        card_ids,
        live_session_count,
        token,
        worktrees,
        ..
    }) = asked.details.as_deref()
    else {
        panic!("{asked:?}")
    };
    assert_eq!(*confirmation, ConfirmationKind::CloseBusyShell);
    assert_eq!(card_ids.as_deref(), Some(&[card.id.clone()][..]));
    assert!(live_session_count.is_none() && token.is_none() && worktrees.is_none());
    // Confirmed: closed, and the call resolves once the shell has ended.
    core.shell_close(close_req(&card.id, true)).await.unwrap();
    assert!(core.shells_list().await.unwrap().is_empty());
    wait_shell_gone(&h, &card.id).await;
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_kills_a_command_that_ignores_hangup() {
    let h = Harness::new().await;
    let core = h.core();
    let card = live_card(&h, "stubborn").await;
    core.shell_open(open_req(&card.id)).await.unwrap();
    let log = FrameLog::default();
    core.shell_attach(attach_req(&card.id), log.sink())
        .await
        .unwrap();
    core.shell_write(write_req(
        &card.id,
        "sh -c 'trap \"\" HUP TERM; echo mypid:$$: ; while :; do sleep 1; done'\n",
    ))
    .await
    .unwrap();
    log.wait_for(|_| child_pid(&terminal_text(&log)).is_some())
        .await;
    let pid = child_pid(&terminal_text(&log)).unwrap();
    assert!(alive(pid));
    core.shell_close(close_req(&card.id, true)).await.unwrap();
    let deadline = tokio::time::Instant::now() + WAIT;
    while alive(pid) {
        assert!(tokio::time::Instant::now() < deadline, "the job survived");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn archive_delete_and_space_archive_close_the_shell_without_asking() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let mut cards = Vec::new();
    for name in ["a", "b", "c", "d"] {
        let dir = h.tmp.path().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let card = h.card_in(&board, name, &dir).await;
        h.start(&card.id).await;
        // A running command does not stop an archive either.
        core.shell_open(open_req(&card.id)).await.unwrap();
        core.shell_write(write_req(&card.id, "sleep 300\n"))
            .await
            .unwrap();
        end_session(&h, &card.id).await;
        cards.push(card);
    }
    assert_eq!(core.shells_list().await.unwrap().len(), 4);
    // The session ending left every shell running.
    let [a, b, c, d] = &cards[..] else { panic!() };

    core.card_archive(CardArchiveRequest {
        card_id: a.id.clone(),
    })
    .await
    .unwrap();
    wait_shell_gone(&h, &a.id).await;

    core.cards_archive(CardsArchiveRequest {
        card_ids: vec![b.id.clone()],
    })
    .await
    .unwrap();
    wait_shell_gone(&h, &b.id).await;

    core.card_delete(CardDeleteRequest {
        card_id: c.id.clone(),
        confirmed: true,
    })
    .await
    .unwrap();
    wait_shell_gone(&h, &c.id).await;

    assert_eq!(core.shells_list().await.unwrap().len(), 1);
    core.board_archive(BoardArchiveRequest {
        board_id: board.id.clone(),
    })
    .await
    .unwrap();
    wait_shell_gone(&h, &d.id).await;
    assert!(core.shells_list().await.unwrap().is_empty());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_archive_leaves_the_shell_running() {
    let h = Harness::new().await;
    let core = h.core();
    let card = live_card(&h, "live").await;
    core.shell_open(open_req(&card.id)).await.unwrap();
    // The card has a live session: the archive is refused and the shell is not closed.
    assert_eq!(
        code(
            core.card_archive(CardArchiveRequest {
                card_id: card.id.clone()
            })
            .await
        ),
        ErrorCode::SessionActive
    );
    assert_eq!(core.shells_list().await.unwrap().len(), 1);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_the_worktree_closes_the_shell_that_started_in_it() {
    let h = Harness::new().await;
    let core = h.core();
    let repo = h.tmp.path().join("repo");
    init_repo(&repo);
    let board = h.board().await;
    let card = core
        .card_create(CardCreateRequest {
            remote_control: None,
            board_id: board.id.clone(),
            title: "wt".into(),
            model: None,
            permission_mode: None,
            draft_prompt: None,
            agent: None,
            generic_command: None,
            color: None,
            tag_ids: None,
            repository_ids: None,
            directories: Some(vec![CardDirectoryInput {
                role: DirectoryRole::Primary,
                path: repo.to_string_lossy().into_owned(),
                mode: DirectoryMode::NewWorktree,
                branch_name: Some("shell-branch".into()),
                base_ref: None,
            }]),
        })
        .await
        .unwrap();
    h.start(&card.id).await;
    let info = core.shell_open(open_req(&card.id)).await.unwrap();
    let detail = core
        .card_get(CardGetRequest {
            card_id: card.id.clone(),
        })
        .await
        .unwrap();
    let worktree = detail.directories[0].worktree.clone().unwrap();
    assert_eq!(info.cwd, worktree.path, "the shell starts in the worktree");
    end_session(&h, &card.id).await;
    assert_eq!(core.shells_list().await.unwrap().len(), 1);

    // The first call asks and closes nothing.
    let prompt = core
        .worktree_remove(WorktreeRemoveRequest {
            worktree_id: worktree.id.clone(),
            confirmation: None,
        })
        .await
        .unwrap_err();
    let Some(ErrorDetails::Confirmation {
        token: Some(token), ..
    }) = prompt.details.as_deref()
    else {
        panic!("{prompt:?}")
    };
    assert_eq!(core.shells_list().await.unwrap().len(), 1);
    core.worktree_remove(WorktreeRemoveRequest {
        worktree_id: worktree.id.clone(),
        confirmation: Some(WorktreeRemoveConfirmation {
            kind: WorktreeConfirmationKind::RemoveWorktree,
            token: token.clone(),
        }),
    })
    .await
    .unwrap();
    wait_shell_gone(&h, &card.id).await;
    assert!(!std::path::Path::new(&worktree.path).exists());
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn quit_reports_busy_shells_and_closes_every_shell() {
    let h = Harness::new().await;
    let core = h.core();
    let board = h.board().await;
    let dir_a = h.tmp.path().join("qa");
    let dir_b = h.tmp.path().join("qb");
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::create_dir_all(&dir_b).unwrap();
    let busy = h.card_in(&board, "busy", &dir_a).await;
    let idle = h.card_in(&board, "idle", &dir_b).await;
    for card in [&busy, &idle] {
        h.start(&card.id).await;
        core.shell_open(open_req(&card.id)).await.unwrap();
        end_session(&h, &card.id).await;
    }

    // One busy shell and one idle: the quit asks, naming the busy one only.
    core.shell_write(write_req(&busy.id, "sleep 300\n"))
        .await
        .unwrap();
    wait_busy(&h, 1).await;
    assert!(!core.request_quit().await);
    let asked = h
        .events
        .wait_for(|e| matches!(e, CoreEvent::QuitRequested(_)))
        .await;
    let CoreEvent::QuitRequested(asked) = asked else {
        unreachable!()
    };
    assert_eq!(asked.live_session_count, 0);
    assert!(asked.card_ids.is_empty());
    assert_eq!(asked.busy_shell_card_ids, vec![busy.id.clone()]);

    let e = core
        .app_quit(AppQuitRequest { confirmed: false })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::ConfirmationRequired);
    let Some(ErrorDetails::Confirmation {
        confirmation,
        live_session_count,
        card_ids,
        ..
    }) = e.details.as_deref()
    else {
        panic!("{e:?}")
    };
    assert_eq!(*confirmation, ConfirmationKind::QuitWithLiveSessions);
    assert_eq!(*live_session_count, Some(0));
    assert_eq!(card_ids.as_deref(), Some(&[busy.id.clone()][..]));
    assert_eq!(core.shells_list().await.unwrap().len(), 2);

    core.app_quit(AppQuitRequest { confirmed: true })
        .await
        .unwrap();
    assert!(core.shells_list().await.unwrap().is_empty());
    wait_shell_gone(&h, &busy.id).await;
    wait_shell_gone(&h, &idle.id).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_idle_shell_does_not_hold_up_a_quit_and_is_closed_by_it() {
    let h = Harness::new().await;
    let core = h.core();
    let card = live_card(&h, "idle").await;
    core.shell_open(open_req(&card.id)).await.unwrap();
    end_session(&h, &card.id).await;
    // No live session and no busy shell: the wrapper may exit, after the shells are closed.
    assert_eq!(core.quit_blocker_count(), 0);
    assert!(core.request_quit().await);
    assert!(core.shells_list().await.unwrap().is_empty());
    wait_shell_gone(&h, &card.id).await;
    core.app_quit(AppQuitRequest { confirmed: false })
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_environment_is_the_parents_without_claude_and_switchyard_variables() {
    let mut h = Harness::new().await;
    // Reopen on the same data directory with an environment that holds what must be removed.
    h.core
        .take()
        .unwrap()
        .app_quit(AppQuitRequest { confirmed: true })
        .await
        .unwrap();
    let mut config = h.config();
    config.parent_env.extend(
        [
            ("ANTHROPIC_API_KEY", "must-not-reach-the-shell"),
            ("CLAUDECODE", "1"),
            ("CLAUDE_CONFIG_DIR", "/nope"),
            ("SWITCHYARD_DATA_DIR", "/nope"),
            ("SY_KEPT", "kept"),
            ("TERM", "dumb"),
        ]
        .map(|(k, v)| (k.into(), v.into())),
    );
    h.core = Some(AppCore::open_with(config, h.deps()).await.unwrap());
    let core = h.core();
    let card = live_card(&h, "env").await;
    core.shell_open(open_req(&card.id)).await.unwrap();
    let log = FrameLog::default();
    core.shell_attach(attach_req(&card.id), log.sink())
        .await
        .unwrap();
    core.shell_write(write_req(
        &card.id,
        "printf 'E:%s:%s:%s:%s:%s:%s:\\n' \"$TERM\" \"$COLORTERM\" \"${ANTHROPIC_API_KEY-u}\" \"${CLAUDECODE-u}\" \"${CLAUDE_CONFIG_DIR-u}${SWITCHYARD_DATA_DIR-u}\" \"$SY_KEPT\"\n",
    ))
    .await
    .unwrap();
    log.wait_for(|_| terminal_text(&log).contains("E:xterm"))
        .await;
    let text = terminal_text(&log);
    assert!(
        text.contains("E:xterm-256color:truecolor:u:u:uu:kept:"),
        "{text}"
    );
    assert!(!text.contains("must-not-reach-the-shell"));
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_ending_or_restarting_leaves_the_shell_running() {
    let h = Harness::new().await;
    let core = h.core();
    let card = live_card(&h, "outlives").await;
    let info = core.shell_open(open_req(&card.id)).await.unwrap();
    end_session(&h, &card.id).await;
    assert_eq!(core.shells_list().await.unwrap(), vec![info]);
    h.start(&card.id).await;
    assert_eq!(core.shells_list().await.unwrap().len(), 1);
    h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quit_that_starts_while_a_shell_opens_closes_that_shell_and_refuses_later_opens() {
    let h = Harness::new().await;
    let core = h.core();
    let card = live_card(&h, "race").await;
    let (reached, release) = core.pause_next_shell_open_for_test();
    let opening = async { core.shell_open(open_req(&card.id)).await };
    let quitting = async {
        reached.notified().await;
        // The open has passed its checks and holds the opening lock; the quit must wait for it.
        let quit = core.app_quit(AppQuitRequest { confirmed: true });
        tokio::pin!(quit);
        tokio::select! {
            _ = &mut quit => panic!("the quit did not wait for the shell that was opening"),
            () = tokio::time::sleep(std::time::Duration::from_millis(300)) => {}
        }
        release.notify_one();
        quit.await.unwrap();
    };
    let (opened, ()) = tokio::join!(opening, quitting);
    opened.unwrap();
    assert!(
        core.shells_list().await.unwrap().is_empty(),
        "the shell outlived the quit"
    );
    assert_eq!(
        code(core.shell_open(open_req(&card.id)).await),
        ErrorCode::InvalidState
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn started_is_announced_before_ended_even_for_a_shell_that_exits_at_once() {
    // A program that exits at once: the end must still come second.
    let mut h = Harness::new().await;
    h.core
        .take()
        .unwrap()
        .app_quit(AppQuitRequest { confirmed: true })
        .await
        .unwrap();
    let mut config = h.config();
    config.shell_program = Some("/usr/bin/true".into());
    h.core = Some(AppCore::open_with(config, h.deps()).await.unwrap());
    let card = live_card(&h, "instant").await;
    h.core().shell_open(open_req(&card.id)).await.unwrap();
    wait_shell_gone(&h, &card.id).await;
    let events = shell_events(&h, &card.id);
    assert_eq!(events.len(), 2);
    assert!(events[0].is_some() && events[1].is_none(), "{events:?}");
    h.finish().await;
}
