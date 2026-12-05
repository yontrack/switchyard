//! `worktrees_remove` (`commands.md` section 4.9, issue #17): the bulk removal of the
//! worktrees of a card, a list of cards or a board, with a real git repository and the
//! production `GitWorktreeOps`.

mod common;

use std::path::{Path, PathBuf};

use common::*;
use switchyard_app::CoreEvent;
use switchyard_model::*;

struct Fx {
    h: Harness,
    repo: PathBuf,
    board: Board,
}

async fn fx() -> Fx {
    let h = Harness::new().await;
    let repo = h.tmp.path().join("repo");
    init_repo(&repo);
    let board = h.board().await;
    Fx { h, repo, board }
}

/// A card with a `newWorktree` directory whose worktree is created now (no session).
async fn card_with_worktree(f: &Fx, branch: &str) -> (CardDetail, WorktreeInfo) {
    let core = f.h.core();
    let card = core
        .card_create(CardCreateRequest {
            remote_control: None,
            board_id: f.board.id.clone(),
            title: branch.into(),
            model: None,
            permission_mode: None,
            draft_prompt: None,
            agent: None,
            generic_command: None,
            color: None,
            tag_ids: None,
            directories: Some(vec![CardDirectoryInput {
                role: DirectoryRole::Primary,
                path: f.repo.to_string_lossy().into_owned(),
                mode: DirectoryMode::NewWorktree,
                branch_name: Some(branch.into()),
                base_ref: None,
            }]),
            repository_ids: None,
        })
        .await
        .unwrap();
    let dir = core
        .worktree_create(WorktreeCreateRequest {
            card_id: card.id.clone(),
            directory_id: card.directories[0].id.clone(),
            recreate_branch: None,
        })
        .await
        .unwrap();
    (card, dir.worktree.unwrap())
}

fn dirty(wt: &WorktreeInfo) {
    std::fs::write(Path::new(&wt.path).join("dirty.txt"), "x").unwrap();
}

fn card_scope(c: &CardDetail) -> WorktreesScope {
    WorktreesScope::Card {
        card_id: c.id.clone(),
    }
}

async fn call(
    f: &Fx,
    scope: &WorktreesScope,
    conf: Option<(WorktreesConfirmationKind, &str)>,
    keep_dirty: Option<bool>,
) -> Result<WorktreesRemoveResult, CoreError> {
    f.h.core()
        .worktrees_remove(WorktreesRemoveRequest {
            scope: scope.clone(),
            confirmation: conf.map(|(kind, token)| WorktreesRemoveConfirmation {
                kind,
                token: token.into(),
            }),
            keep_dirty,
        })
        .await
}

struct Prompt {
    kind: ConfirmationKind,
    token: String,
    items: Vec<WorktreeRemovalItem>,
    card_ids: Option<Vec<String>>,
    changed_files: Option<u32>,
    worktree_path: Option<String>,
}

fn prompt(e: CoreError) -> Prompt {
    assert_eq!(e.code, ErrorCode::ConfirmationRequired, "{e:?}");
    match e.details.as_deref() {
        Some(ErrorDetails::Confirmation {
            confirmation,
            token,
            worktrees,
            card_ids,
            changed_files,
            worktree_path,
            ..
        }) => Prompt {
            kind: *confirmation,
            token: token.clone().expect("a token"),
            items: worktrees.clone().expect("a listing"),
            card_ids: card_ids.clone(),
            changed_files: *changed_files,
            worktree_path: worktree_path.clone(),
        },
        other => panic!("{other:?}"),
    }
}

const T1: WorktreesConfirmationKind = WorktreesConfirmationKind::RemoveWorktrees;
const T2: WorktreesConfirmationKind = WorktreesConfirmationKind::RemoveDirtyWorktrees;

/// Both steps for scopes with nothing dirty: the first call, then the token.
async fn remove_clean(f: &Fx, scope: &WorktreesScope) -> WorktreesRemoveResult {
    let p = prompt(call(f, scope, None, None).await.unwrap_err());
    assert_eq!(p.kind, ConfirmationKind::RemoveWorktrees);
    call(f, scope, Some((T1, &p.token)), None).await.unwrap()
}

fn gone(wt: &WorktreeInfo) -> bool {
    !Path::new(&wt.path).exists()
}

async fn branch_exists(f: &Fx, branch: &str) -> bool {
    let out = std::process::Command::new("git")
        .args([
            "rev-parse",
            "--verify",
            "-q",
            &format!("refs/heads/{branch}"),
        ])
        .current_dir(&f.repo)
        .output()
        .unwrap();
    out.status.success()
}

#[tokio::test(flavor = "multi_thread")]
async fn no_worktree_returns_at_once_without_confirmation() {
    let f = fx().await;
    let card = f.h.card(&f.board, "in place").await;
    let r = call(&f, &card_scope(&card), None, None).await.unwrap();
    assert_eq!(r, WorktreesRemoveResult::default());
    let r = call(
        &f,
        &WorktreesScope::Board {
            board_id: f.board.id.clone(),
        },
        None,
        None,
    )
    .await
    .unwrap();
    assert_eq!(r, WorktreesRemoveResult::default());
    // A worktree directory whose worktree was never created has nothing to remove either.
    let c =
        f.h.core()
            .card_create(CardCreateRequest {
                remote_control: None,
                board_id: f.board.id.clone(),
                title: "later".into(),
                model: None,
                permission_mode: None,
                draft_prompt: None,
                agent: None,
                generic_command: None,
                color: None,
                tag_ids: None,
                directories: Some(vec![CardDirectoryInput {
                    role: DirectoryRole::Primary,
                    path: f.repo.to_string_lossy().into_owned(),
                    mode: DirectoryMode::NewWorktree,
                    branch_name: Some("later".into()),
                    base_ref: None,
                }]),
                repository_ids: None,
            })
            .await
            .unwrap();
    assert_eq!(
        call(&f, &card_scope(&c), None, None).await.unwrap(),
        WorktreesRemoveResult::default()
    );
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_scopes_are_not_found() {
    let f = fx().await;
    for scope in [
        WorktreesScope::Card {
            card_id: "nope".into(),
        },
        WorktreesScope::Cards {
            card_ids: vec!["nope".into()],
        },
        WorktreesScope::Board {
            board_id: "nope".into(),
        },
    ] {
        assert_eq!(
            call(&f, &scope, None, None).await.unwrap_err().code,
            ErrorCode::NotFound
        );
    }
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn all_clean_takes_the_first_step_and_keeps_the_branch() {
    let f = fx().await;
    let (card, wt) = card_with_worktree(&f, "clean").await;
    let scope = card_scope(&card);
    let p = prompt(call(&f, &scope, None, None).await.unwrap_err());
    assert_eq!(p.kind, ConfirmationKind::RemoveWorktrees);
    assert_eq!(p.token.len(), 32);
    assert_eq!(p.items.len(), 1);
    let item = &p.items[0];
    assert_eq!(item.worktree_id, wt.id);
    assert_eq!(item.card_id, card.id);
    assert_eq!(item.path, wt.path);
    assert_eq!(item.branch, "clean");
    assert!(!item.dirty);
    assert_eq!(p.card_ids, None);
    assert_eq!(p.changed_files, Some(0));
    assert_eq!(p.worktree_path, None);
    assert!(!gone(&wt), "the first call removes nothing");
    let r = call(&f, &scope, Some((T1, &p.token)), None).await.unwrap();
    assert_eq!(r.removed, vec![wt.id.clone()]);
    assert!(r.kept_dirty.is_empty() && r.skipped_card_ids.is_empty() && r.failed.is_empty());
    assert!(gone(&wt));
    assert!(branch_exists(&f, "clean").await, "the branch is kept");
    // The row keeps removedAt, so a later start recreates it.
    let rows =
        f.h.core()
            .worktree_list(WorktreeListRequest {
                repo_path: None,
                card_id: None,
                include_removed: Some(true),
            })
            .await
            .unwrap();
    assert!(rows.len() == 1 && rows[0].removed_at.is_some());
    // Already removed: excluded, so nothing to do and no confirmation.
    assert_eq!(
        call(&f, &scope, None, None).await.unwrap(),
        WorktreesRemoveResult::default()
    );
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dirty_worktree_needs_the_second_step_and_is_forced() {
    let f = fx().await;
    let (a, wa) = card_with_worktree(&f, "ca").await;
    let (b, wb) = card_with_worktree(&f, "cb").await;
    dirty(&wb);
    let scope = WorktreesScope::Cards {
        card_ids: vec![a.id.clone(), b.id.clone()],
    };
    let p1 = prompt(call(&f, &scope, None, None).await.unwrap_err());
    assert_eq!(p1.items.len(), 2);
    assert_eq!(p1.items.iter().filter(|i| i.dirty).count(), 1);
    assert_eq!(p1.changed_files, Some(1));
    let p2 = prompt(
        call(&f, &scope, Some((T1, &p1.token)), None)
            .await
            .unwrap_err(),
    );
    assert_eq!(p2.kind, ConfirmationKind::RemoveDirtyWorktrees);
    assert_eq!(p2.items.len(), 1, "only the dirty ones");
    assert_eq!(p2.items[0].worktree_id, wb.id);
    assert!(p2.items[0].dirty);
    assert_eq!(p2.items[0].changed_files, 1);
    assert_eq!(p2.changed_files, Some(1));
    assert!(!gone(&wa) && !gone(&wb), "nothing is removed before T2");
    let r = call(&f, &scope, Some((T2, &p2.token)), None).await.unwrap();
    assert_eq!(r.removed.len(), 2);
    assert!(r.kept_dirty.is_empty() && r.failed.is_empty());
    assert!(gone(&wa) && gone(&wb));
    assert!(branch_exists(&f, "cb").await);
    let _ = a;
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn keep_dirty_leaves_the_dirty_ones_and_removes_the_clean_ones() {
    let f = fx().await;
    let (_a, wa) = card_with_worktree(&f, "ka").await;
    let (_b, wb) = card_with_worktree(&f, "kb").await;
    dirty(&wb);
    let scope = WorktreesScope::Board {
        board_id: f.board.id.clone(),
    };
    let p1 = prompt(call(&f, &scope, None, None).await.unwrap_err());
    let p2 = prompt(
        call(&f, &scope, Some((T1, &p1.token)), None)
            .await
            .unwrap_err(),
    );
    let r = call(&f, &scope, Some((T2, &p2.token)), Some(true))
        .await
        .unwrap();
    assert_eq!(r.removed, vec![wa.id.clone()]);
    assert_eq!(r.kept_dirty, vec![wb.id.clone()]);
    assert!(gone(&wa) && !gone(&wb));
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn keep_dirty_is_ignored_without_the_second_step() {
    let f = fx().await;
    let (_a, wa) = card_with_worktree(&f, "ia").await;
    let scope = WorktreesScope::Board {
        board_id: f.board.id.clone(),
    };
    // keepDirty on a first call changes nothing: still the prompt.
    let p1 = prompt(call(&f, &scope, None, Some(true)).await.unwrap_err());
    assert_eq!(p1.kind, ConfirmationKind::RemoveWorktrees);
    // Nothing dirty: the first step removes, whatever keepDirty says.
    let r = call(&f, &scope, Some((T1, &p1.token)), Some(true))
        .await
        .unwrap();
    assert_eq!(r.removed, vec![wa.id.clone()]);
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worktree_dirtied_after_the_listing_needs_the_second_step() {
    let f = fx().await;
    let (_a, wa) = card_with_worktree(&f, "da").await;
    let scope = WorktreesScope::Board {
        board_id: f.board.id.clone(),
    };
    let p1 = prompt(call(&f, &scope, None, None).await.unwrap_err());
    assert!(!p1.items[0].dirty);
    dirty(&wa);
    // The first token is never enough for a dirty worktree: it is not forced.
    let p2 = prompt(
        call(&f, &scope, Some((T1, &p1.token)), None)
            .await
            .unwrap_err(),
    );
    assert_eq!(p2.kind, ConfirmationKind::RemoveDirtyWorktrees);
    assert!(!gone(&wa));
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_second_token_forces_only_the_worktrees_its_prompt_listed() {
    let f = fx().await;
    let (_a, wa) = card_with_worktree(&f, "sa").await;
    let (_b, wb) = card_with_worktree(&f, "sb").await;
    dirty(&wa);
    let scope = WorktreesScope::Board {
        board_id: f.board.id.clone(),
    };
    let p1 = prompt(call(&f, &scope, None, None).await.unwrap_err());
    let p2 = prompt(
        call(&f, &scope, Some((T1, &p1.token)), None)
            .await
            .unwrap_err(),
    );
    assert_eq!(p2.items.len(), 1);
    // Dirtied between the first and the second step: not in the prompt, so not forced.
    dirty(&wb);
    let r = call(&f, &scope, Some((T2, &p2.token)), None).await.unwrap();
    assert_eq!(r.removed, vec![wa.id.clone()]);
    assert_eq!(r.kept_dirty, vec![wb.id.clone()]);
    assert!(gone(&wa) && !gone(&wb));
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn tokens_are_single_use_and_bound_to_scope_and_step() {
    let f = fx().await;
    let (a, wa) = card_with_worktree(&f, "ta").await;
    let (b, wb) = card_with_worktree(&f, "tb").await;
    let sa = card_scope(&a);
    let sb = card_scope(&b);
    let p = prompt(call(&f, &sa, None, None).await.unwrap_err());
    // A token of another scope: back to the first step, and the token is spent.
    let again = prompt(call(&f, &sb, Some((T1, &p.token)), None).await.unwrap_err());
    assert_eq!(again.kind, ConfirmationKind::RemoveWorktrees);
    assert_ne!(again.token, p.token);
    let spent = prompt(call(&f, &sa, Some((T1, &p.token)), None).await.unwrap_err());
    assert_eq!(spent.kind, ConfirmationKind::RemoveWorktrees);
    // The wrong step for a first token.
    let wrong = prompt(
        call(&f, &sa, Some((T2, &spent.token)), None)
            .await
            .unwrap_err(),
    );
    assert_eq!(wrong.kind, ConfirmationKind::RemoveWorktrees);
    // Garbage.
    let garbage = prompt(
        call(&f, &sa, Some((T1, "garbage")), None)
            .await
            .unwrap_err(),
    );
    assert_eq!(garbage.kind, ConfirmationKind::RemoveWorktrees);
    // A single-worktree token does not open the bulk command.
    let single =
        f.h.core()
            .worktree_remove(WorktreeRemoveRequest {
                worktree_id: wa.id.clone(),
                confirmation: None,
            })
            .await
            .unwrap_err();
    let single_token = match single.details.as_deref() {
        Some(ErrorDetails::Confirmation { token: Some(t), .. }) => t.clone(),
        other => panic!("{other:?}"),
    };
    let e = prompt(
        call(&f, &sa, Some((T1, &single_token)), None)
            .await
            .unwrap_err(),
    );
    assert_eq!(e.kind, ConfirmationKind::RemoveWorktrees);
    // A second-step token is not a first-step token.
    dirty(&wa);
    let p1 = prompt(call(&f, &sa, None, None).await.unwrap_err());
    let p2 = prompt(
        call(&f, &sa, Some((T1, &p1.token)), None)
            .await
            .unwrap_err(),
    );
    assert_eq!(p2.kind, ConfirmationKind::RemoveDirtyWorktrees);
    let back = prompt(
        call(&f, &sa, Some((T1, &p2.token)), None)
            .await
            .unwrap_err(),
    );
    assert_eq!(back.kind, ConfirmationKind::RemoveWorktrees);
    // T2 of another scope is refused too, and T2 is spent after use.
    let p1 = prompt(call(&f, &sa, None, None).await.unwrap_err());
    let p2 = prompt(
        call(&f, &sa, Some((T1, &p1.token)), None)
            .await
            .unwrap_err(),
    );
    let back = prompt(
        call(&f, &sb, Some((T2, &p2.token)), None)
            .await
            .unwrap_err(),
    );
    assert_eq!(back.kind, ConfirmationKind::RemoveWorktrees);
    assert!(!gone(&wa) && !gone(&wb));
    let p1 = prompt(call(&f, &sa, None, None).await.unwrap_err());
    let p2 = prompt(
        call(&f, &sa, Some((T1, &p1.token)), None)
            .await
            .unwrap_err(),
    );
    let r = call(&f, &sa, Some((T2, &p2.token)), None).await.unwrap();
    assert_eq!(r.removed, vec![wa.id.clone()]);
    let reuse = call(&f, &sb, Some((T2, &p2.token)), None)
        .await
        .unwrap_err();
    assert_eq!(prompt(reuse).kind, ConfirmationKind::RemoveWorktrees);
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expired_token_goes_back_to_the_first_step() {
    let f = fx().await;
    let (a, wa) = card_with_worktree(&f, "ea").await;
    let scope = card_scope(&a);
    let p = prompt(call(&f, &scope, None, None).await.unwrap_err());
    f.h.clock.advance(5 * 60 * 1000 + 1).await;
    let again = prompt(
        call(&f, &scope, Some((T1, &p.token)), None)
            .await
            .unwrap_err(),
    );
    assert_eq!(again.kind, ConfirmationKind::RemoveWorktrees);
    assert!(!gone(&wa));
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_live_card_is_session_active_for_its_own_scope_and_skipped_in_bulk() {
    let f = fx().await;
    let (live, wl) = card_with_worktree(&f, "live").await;
    let (idle, wi) = card_with_worktree(&f, "idle").await;
    let (_idle2, wi2) = card_with_worktree(&f, "idle2").await;
    f.h.start(&live.id).await;
    assert_eq!(
        call(&f, &card_scope(&live), None, None)
            .await
            .unwrap_err()
            .code,
        ErrorCode::SessionActive
    );
    // A live card in a list of cards is skipped as on a board, never `sessionActive`.
    let cards = WorktreesScope::Cards {
        card_ids: vec![live.id.clone(), idle.id.clone()],
    };
    let board = WorktreesScope::Board {
        board_id: f.board.id.clone(),
    };
    for (scope, idle) in [(&cards, &wi), (&board, &wi2)] {
        let p = prompt(call(&f, scope, None, None).await.unwrap_err());
        assert_eq!(p.card_ids, Some(vec![live.id.clone()]));
        assert!(p.items.iter().all(|i| i.card_id != live.id));
        let r = call(&f, scope, Some((T1, &p.token)), None).await.unwrap();
        assert_eq!(r.skipped_card_ids, vec![live.id.clone()]);
        assert!(r.removed.contains(&idle.id));
        assert!(!gone(&wl));
    }
    // Only the live card left: no confirmation, listed again.
    let r = call(&f, &board, None, None).await.unwrap();
    assert_eq!(r.skipped_card_ids, vec![live.id.clone()]);
    assert!(r.removed.is_empty() && gone(&wi) && gone(&wi2));
    let _ =
        f.h.core()
            .session_stop(SessionStopRequest {
                card_id: live.id.clone(),
            })
            .await;
    f.h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(_)))
        .await;
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_git_failure_is_reported_and_the_others_continue() {
    let f = fx().await;
    let (_a, wa) = card_with_worktree(&f, "fa").await;
    let (_b, wb) = card_with_worktree(&f, "fb").await;
    let (_c, wc) = card_with_worktree(&f, "fc").await;
    // A locked worktree cannot be removed.
    sh(&f.repo, &["worktree", "lock", &wb.path]);
    let scope = WorktreesScope::Board {
        board_id: f.board.id.clone(),
    };
    let r = remove_clean(&f, &scope).await;
    assert_eq!(r.removed.len(), 2);
    assert!(r.removed.contains(&wa.id) && r.removed.contains(&wc.id));
    assert_eq!(r.failed.len(), 1);
    assert_eq!(r.failed[0].worktree_id, wb.id);
    assert_eq!(r.failed[0].path, wb.path);
    assert!(!r.failed[0].message.is_empty() && !r.failed[0].message.contains('\n'));
    assert!(gone(&wa) && gone(&wc) && !gone(&wb));
    // The failed one is still listed and not marked removed.
    let p = prompt(call(&f, &scope, None, None).await.unwrap_err());
    assert_eq!(p.items.len(), 1);
    assert_eq!(p.items[0].worktree_id, wb.id);
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn board_and_card_lists_include_archived_cards() {
    let f = fx().await;
    let (a, wa) = card_with_worktree(&f, "ga").await;
    let (b, wb) = card_with_worktree(&f, "gb").await;
    let (_c, wc) = card_with_worktree(&f, "gc").await;
    f.h.core()
        .card_archive(CardArchiveRequest {
            card_id: b.id.clone(),
        })
        .await
        .unwrap();
    // A list of cards: those cards, archived or not, each once, in card order.
    let cards = WorktreesScope::Cards {
        card_ids: vec![b.id.clone(), a.id.clone(), b.id.clone()],
    };
    let p = prompt(call(&f, &cards, None, None).await.unwrap_err());
    assert_eq!(
        p.items
            .iter()
            .map(|i| i.card_id.clone())
            .collect::<Vec<_>>(),
        vec![a.id.clone(), b.id.clone()]
    );
    // The token is bound to the set of cards, in any order: another set is refused.
    let other = WorktreesScope::Cards {
        card_ids: vec![a.id.clone()],
    };
    let refused = prompt(
        call(&f, &other, Some((T1, &p.token)), None)
            .await
            .unwrap_err(),
    );
    assert_eq!(refused.kind, ConfirmationKind::RemoveWorktrees);
    let p = prompt(call(&f, &cards, None, None).await.unwrap_err());
    let reordered = WorktreesScope::Cards {
        card_ids: vec![a.id.clone(), b.id.clone()],
    };
    let r = call(&f, &reordered, Some((T1, &p.token)), None)
        .await
        .unwrap();
    let mut removed = r.removed.clone();
    removed.sort();
    let mut want = vec![wa.id.clone(), wb.id.clone()];
    want.sort();
    assert_eq!(removed, want);
    assert!(gone(&wa) && gone(&wb) && !gone(&wc));
    // 1 to 1,000 IDs.
    for bad in [vec![], (0..1001).map(|i| i.to_string()).collect()] {
        let scope = WorktreesScope::Cards { card_ids: bad };
        assert_eq!(
            call(&f, &scope, None, None).await.unwrap_err().code,
            ErrorCode::InvalidArgument
        );
    }
    // Board: every card, the archived one included.
    let board = WorktreesScope::Board {
        board_id: f.board.id.clone(),
    };
    let (d, wd) = card_with_worktree(&f, "gd").await;
    f.h.core()
        .card_archive(CardArchiveRequest {
            card_id: d.id.clone(),
        })
        .await
        .unwrap();
    let p = prompt(call(&f, &board, None, None).await.unwrap_err());
    let mut ids: Vec<_> = p.items.iter().map(|i| i.worktree_id.clone()).collect();
    ids.sort();
    let mut want = vec![wc.id.clone(), wd.id.clone()];
    want.sort();
    assert_eq!(ids, want);
    let r = call(&f, &board, Some((T1, &p.token)), None).await.unwrap();
    assert_eq!(r.removed.len(), 2);
    assert!(gone(&wc) && gone(&wd));
    // Archived boards are accepted, and the archived card's scope works.
    assert!(call(&f, &card_scope(&b), None, None).await.is_ok());
    f.h.finish().await;
}
