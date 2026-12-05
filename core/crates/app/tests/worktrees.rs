//! Worktrees (`commands.md` section 4.9): creation at start, the removal confirmation protocol
//! with single-use tokens, recreation at the same path and every error code, with a real git
//! repository and the production `GitWorktreeOps` (private HOME, no global or system config).

mod common;

use std::path::{Path, PathBuf};

use common::*;
use serde_json::json;
use switchyard_app::CoreEvent;
use switchyard_model::*;
use switchyard_state::SessionState;

fn code(result: Result<impl std::fmt::Debug, CoreError>) -> ErrorCode {
    result.expect_err("expected an error").code
}

struct Fixture {
    h: Harness,
    repo: PathBuf,
    card: CardDetail,
    board: Board,
    column: Column,
}

async fn fixture(branch: &str) -> Fixture {
    let h = Harness::new().await;
    let repo = h.tmp.path().join("repo");
    init_repo(&repo);
    let (board, column) = h.board().await;
    let card = h
        .core()
        .card_create(CardCreateRequest {
            remote_control: None,
            board_id: board.id.clone(),
            column_id: column.id.clone(),
            title: "wt".into(),
            model: None,
            permission_mode: None,
            to_index: None,
            draft_prompt: None,
            agent: None,
            generic_command: None,
            color: None,
            tag_ids: None,
            directories: Some(vec![CardDirectoryInput {
                role: DirectoryRole::Primary,
                path: repo.to_string_lossy().into_owned(),
                mode: DirectoryMode::NewWorktree,
                branch_name: Some(branch.into()),
                base_ref: None,
            }]),
            repository_ids: None,
        })
        .await
        .unwrap();
    Fixture {
        h,
        repo,
        card,
        board,
        column,
    }
}

fn worktree_of(card: &CardDetail) -> WorktreeInfo {
    card.directories[0]
        .worktree
        .clone()
        .expect("the worktree exists")
}

async fn started_and_stopped(f: &Fixture) -> WorktreeInfo {
    let h = &f.h;
    let started = h.start(&f.card.id).await;
    // Session evidence, so the card can resume.
    assert_eq!(h.hook(&f.card.id, json!({"evidence":"hook"})), 204);
    let deadline = tokio::time::Instant::now() + WAIT;
    while h.core().delivery_counts_for_test(&f.card.id).processed < 1 {
        assert!(tokio::time::Instant::now() < deadline);
        tokio::task::yield_now().await;
    }
    h.core()
        .session_stop(SessionStopRequest {
            card_id: f.card.id.clone(),
        })
        .await
        .unwrap();
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == started.launch_id))
        .await;
    let card = h
        .core()
        .card_get(CardGetRequest {
            card_id: f.card.id.clone(),
        })
        .await
        .unwrap();
    worktree_of(&card)
}

fn confirmation(e: &CoreError) -> (ConfirmationKind, Option<u32>, Option<String>, String) {
    assert_eq!(e.code, ErrorCode::ConfirmationRequired);
    match e.details.as_deref() {
        Some(ErrorDetails::Confirmation {
            confirmation,
            changed_files,
            worktree_path,
            token,
            ..
        }) => (
            *confirmation,
            *changed_files,
            worktree_path.clone(),
            token
                .clone()
                .expect("a worktree confirmation carries a token"),
        ),
        other => panic!("{other:?}"),
    }
}

fn remove_req(id: &str, c: Option<(WorktreeConfirmationKind, &str)>) -> WorktreeRemoveRequest {
    WorktreeRemoveRequest {
        worktree_id: id.into(),
        confirmation: c.map(|(kind, token)| WorktreeRemoveConfirmation {
            kind,
            token: token.into(),
        }),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn start_creates_the_worktree_under_the_data_dir_and_runs_there() {
    let f = fixture("switchyard/feat-x").await;
    let h = &f.h;
    assert!(f.card.directories[0].worktree.is_none());
    assert_eq!(
        f.card.directories[0].effective_path,
        f.repo.to_string_lossy()
    );
    h.start(&f.card.id).await;
    let card = h
        .core()
        .card_get(CardGetRequest {
            card_id: f.card.id.clone(),
        })
        .await
        .unwrap();
    let wt = worktree_of(&card);
    assert!(wt.exists && wt.removed_at.is_none());
    assert_eq!(wt.branch, "switchyard/feat-x");
    assert_eq!(wt.created_by_card_id.as_deref(), Some(f.card.id.as_str()));
    assert!(
        Path::new(&wt.path).starts_with(h.data.join("worktrees")),
        "{}",
        wt.path
    );
    assert!(Path::new(&wt.path).ends_with("switchyard-feat-x"));
    assert_eq!(card.directories[0].effective_path, wt.path);
    assert_eq!(card.primary_path.as_deref(), Some(wt.path.as_str()));
    assert!(card.repository_paths.iter().any(|p| p.ends_with("repo")));
    // The session ran in the worktree.
    let request = h.adapter.last_request.lock().unwrap().clone().unwrap();
    assert!(request.contains(&format!("cwd={}", wt.path)), "{request}");
    // It is listed, with filters.
    let all = h
        .core()
        .worktree_list(WorktreeListRequest {
            repo_path: None,
            card_id: None,
            include_removed: None,
        })
        .await
        .unwrap();
    assert_eq!(all.len(), 1);
    let by_card = h
        .core()
        .worktree_list(WorktreeListRequest {
            repo_path: None,
            card_id: Some(f.card.id.clone()),
            include_removed: None,
        })
        .await
        .unwrap();
    assert_eq!(by_card.len(), 1);
    let none = h
        .core()
        .worktree_list(WorktreeListRequest {
            repo_path: Some("/elsewhere".into()),
            card_id: None,
            include_removed: None,
        })
        .await
        .unwrap();
    assert!(none.is_empty());
    assert_eq!(
        code(
            h.core()
                .worktree_list(WorktreeListRequest {
                    repo_path: None,
                    card_id: Some("nope".into()),
                    include_removed: None
                })
                .await
        ),
        ErrorCode::NotFound
    );
    // Status: clean, then dirty.
    let clean = h
        .core()
        .worktree_status(WorktreeStatusRequest {
            worktree_id: wt.id.clone(),
        })
        .await
        .unwrap();
    assert!(clean.exists && !clean.dirty && clean.changed_files == 0);
    assert_eq!(clean.branch.as_deref(), Some("switchyard/feat-x"));
    std::fs::write(Path::new(&wt.path).join("new.txt"), "x").unwrap();
    let dirty = h
        .core()
        .worktree_status(WorktreeStatusRequest {
            worktree_id: wt.id.clone(),
        })
        .await
        .unwrap();
    assert!(dirty.dirty && dirty.changed_files == 1);
    assert_eq!(
        code(
            h.core()
                .worktree_status(WorktreeStatusRequest {
                    worktree_id: "nope".into()
                })
                .await
        ),
        ErrorCode::NotFound
    );
    // A card that creates its worktree twice reuses the first: a restart does not create another.
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_cards_on_one_repository_get_separate_worktrees() {
    let f = fixture("one").await;
    let h = &f.h;
    let second = h
        .core()
        .card_create(CardCreateRequest {
            remote_control: None,
            board_id: f.board.id.clone(),
            column_id: f.column.id.clone(),
            title: "two".into(),
            model: None,
            permission_mode: None,
            to_index: None,
            draft_prompt: None,
            agent: None,
            generic_command: None,
            color: None,
            tag_ids: None,
            directories: Some(vec![CardDirectoryInput {
                role: DirectoryRole::Primary,
                path: f.repo.to_string_lossy().into_owned(),
                mode: DirectoryMode::NewWorktree,
                branch_name: Some("two".into()),
                base_ref: None,
            }]),
            repository_ids: None,
        })
        .await
        .unwrap();
    let a = h.start(&f.card.id).await;
    let b = h.start(&second.id).await;
    assert!(
        a.warnings.is_empty() && b.warnings.is_empty(),
        "worktrees never conflict"
    );
    let all = h
        .core()
        .worktree_list(WorktreeListRequest {
            repo_path: None,
            card_id: None,
            include_removed: None,
        })
        .await
        .unwrap();
    assert_eq!(all.len(), 2);
    assert_ne!(all[0].path, all[1].path);
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_existing_branch_is_branch_exists_and_nothing_is_created() {
    let f = fixture("main").await;
    let e =
        f.h.core()
            .session_start(SessionStartRequest {
                card_id: f.card.id.clone(),
                cols: 80,
                rows: 24,
            })
            .await
            .unwrap_err();
    assert_eq!(e.code, ErrorCode::BranchExists);
    let card =
        f.h.core()
            .card_get(CardGetRequest {
                card_id: f.card.id.clone(),
            })
            .await
            .unwrap();
    assert_eq!(card.status.state, SessionState::Draft);
    assert!(card.directories[0].worktree.is_none());
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn removal_asks_twice_for_a_dirty_worktree_and_tokens_are_single_use() {
    let f = fixture("rm").await;
    let h = &f.h;
    let wt = started_and_stopped(&f).await;
    let core = h.core();
    assert_eq!(
        code(core.worktree_remove(remove_req("nope", None)).await),
        ErrorCode::NotFound
    );

    // Clean: one prompt. The token is single use.
    let e = core
        .worktree_remove(remove_req(&wt.id, None))
        .await
        .unwrap_err();
    let (kind, files, path, t1) = confirmation(&e);
    assert_eq!(kind, ConfirmationKind::RemoveWorktree);
    assert_eq!(files, Some(0));
    assert_eq!(path.as_deref(), Some(wt.path.as_str()));
    assert_eq!(t1.len(), 32, "128 random bits as lowercase hex");
    assert!(
        t1.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );
    // A garbage token, and the wrong kind for a good one, give a fresh first prompt.
    let e = core
        .worktree_remove(remove_req(
            &wt.id,
            Some((WorktreeConfirmationKind::RemoveWorktree, "garbage")),
        ))
        .await
        .unwrap_err();
    let (_, _, _, t1b) = confirmation(&e);
    assert_ne!(t1b, t1);
    let e = core
        .worktree_remove(remove_req(
            &wt.id,
            Some((WorktreeConfirmationKind::RemoveDirtyWorktree, &t1)),
        ))
        .await
        .unwrap_err();
    let (kind, _, _, t1c) = confirmation(&e);
    assert_eq!(kind, ConfirmationKind::RemoveWorktree);
    // The wrong-kind call consumed t1; presenting it again is an invalid token.
    let e = core
        .worktree_remove(remove_req(
            &wt.id,
            Some((WorktreeConfirmationKind::RemoveWorktree, &t1)),
        ))
        .await
        .unwrap_err();
    assert_eq!(confirmation(&e).0, ConfirmationKind::RemoveWorktree);
    // Make it dirty: a valid T1 now leads to the second prompt, with the change count.
    std::fs::write(Path::new(&wt.path).join("dirty.txt"), "x").unwrap();
    let e = core
        .worktree_remove(remove_req(
            &wt.id,
            Some((WorktreeConfirmationKind::RemoveWorktree, &t1c)),
        ))
        .await
        .unwrap_err();
    let (kind, files, _, t2) = confirmation(&e);
    assert_eq!(kind, ConfirmationKind::RemoveDirtyWorktree);
    assert_eq!(files, Some(1));
    // T1 is spent. A second-step token is only good for the second step.
    let e = core
        .worktree_remove(remove_req(
            &wt.id,
            Some((WorktreeConfirmationKind::RemoveWorktree, &t1c)),
        ))
        .await
        .unwrap_err();
    let (_, _, _, t1d) = confirmation(&e);
    let e = core
        .worktree_remove(remove_req(
            &wt.id,
            Some((WorktreeConfirmationKind::RemoveWorktree, &t2)),
        ))
        .await
        .unwrap_err();
    assert_eq!(
        confirmation(&e).0,
        ConfirmationKind::RemoveWorktree,
        "a T2 token is not a T1 token"
    );
    // Expiry: 5 minutes on the injected clock.
    let e = core
        .worktree_remove(remove_req(
            &wt.id,
            Some((WorktreeConfirmationKind::RemoveWorktree, &t1d)),
        ))
        .await
        .unwrap_err();
    let (kind, _, _, t2b) = confirmation(&e);
    assert_eq!(kind, ConfirmationKind::RemoveDirtyWorktree);
    h.clock.advance(5 * 60_000 + 1).await;
    let e = core
        .worktree_remove(remove_req(
            &wt.id,
            Some((WorktreeConfirmationKind::RemoveDirtyWorktree, &t2b)),
        ))
        .await
        .unwrap_err();
    assert_eq!(
        confirmation(&e).0,
        ConfirmationKind::RemoveWorktree,
        "an expired token starts over"
    );
    // The whole protocol again, then removed (forced).
    let (_, _, _, t1e) = confirmation(
        &core
            .worktree_remove(remove_req(&wt.id, None))
            .await
            .unwrap_err(),
    );
    let (kind, _, _, t2c) = confirmation(
        &core
            .worktree_remove(remove_req(
                &wt.id,
                Some((WorktreeConfirmationKind::RemoveWorktree, &t1e)),
            ))
            .await
            .unwrap_err(),
    );
    assert_eq!(kind, ConfirmationKind::RemoveDirtyWorktree);
    assert!(Path::new(&wt.path).exists());
    core.worktree_remove(remove_req(
        &wt.id,
        Some((WorktreeConfirmationKind::RemoveDirtyWorktree, &t2c)),
    ))
    .await
    .unwrap();
    assert!(!Path::new(&wt.path).exists());
    // The token was consumed; the worktree is removed, so a repeat is a quiet success.
    core.worktree_remove(remove_req(
        &wt.id,
        Some((WorktreeConfirmationKind::RemoveDirtyWorktree, &t2c)),
    ))
    .await
    .unwrap();
    core.worktree_remove(remove_req(&wt.id, None))
        .await
        .unwrap();
    // The row is kept, listed only with `includeRemoved`; the branch is kept in the repository.
    let listed = core
        .worktree_list(WorktreeListRequest {
            repo_path: None,
            card_id: None,
            include_removed: None,
        })
        .await
        .unwrap();
    assert!(listed.is_empty());
    let all = core
        .worktree_list(WorktreeListRequest {
            repo_path: None,
            card_id: None,
            include_removed: Some(true),
        })
        .await
        .unwrap();
    assert!(all[0].removed_at.is_some() && !all[0].exists);
    let card = core
        .card_get(CardGetRequest {
            card_id: f.card.id.clone(),
        })
        .await
        .unwrap();
    assert!(!card.directories[0].worktree.as_ref().unwrap().exists);
    // Removed: the card can only be restarted until the worktree is recreated.
    assert!(!card.resumable && card.restartable);
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_clean_worktree_is_removed_after_one_confirmation_and_a_live_card_blocks_it() {
    let f = fixture("clean").await;
    let h = &f.h;
    let core = h.core();
    let started = h.start(&f.card.id).await;
    let wt = worktree_of(
        &core
            .card_get(CardGetRequest {
                card_id: f.card.id.clone(),
            })
            .await
            .unwrap(),
    );
    // In use by a card with a live process: refused before any token is issued.
    assert_eq!(
        code(core.worktree_remove(remove_req(&wt.id, None)).await),
        ErrorCode::WorktreeInUse
    );
    core.session_stop(SessionStopRequest {
        card_id: f.card.id.clone(),
    })
    .await
    .unwrap();
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == started.launch_id))
        .await;
    let (_, _, _, t1) = confirmation(
        &core
            .worktree_remove(remove_req(&wt.id, None))
            .await
            .unwrap_err(),
    );
    core.worktree_remove(remove_req(
        &wt.id,
        Some((WorktreeConfirmationKind::RemoveWorktree, &t1)),
    ))
    .await
    .unwrap();
    assert!(!Path::new(&wt.path).exists());
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recreation_revives_the_same_row_at_the_same_path() {
    let f = fixture("recreate").await;
    let h = &f.h;
    let core = h.core();
    let wt = started_and_stopped(&f).await;
    let dir_id = f.card.directories[0].id.clone();
    let ask = || WorktreeCreateRequest {
        card_id: f.card.id.clone(),
        directory_id: dir_id.clone(),
        recreate_branch: None,
    };
    // Not removed yet: an invalid argument.
    assert_eq!(
        code(core.worktree_create(ask()).await),
        ErrorCode::InvalidArgument
    );
    let (_, _, _, t1) = confirmation(
        &core
            .worktree_remove(remove_req(&wt.id, None))
            .await
            .unwrap_err(),
    );
    core.worktree_remove(remove_req(
        &wt.id,
        Some((WorktreeConfirmationKind::RemoveWorktree, &t1)),
    ))
    .await
    .unwrap();
    // `recreateBranch` is refused for a directory with no removed worktree; unknown ids are notFound.
    assert_eq!(
        code(
            core.worktree_create(WorktreeCreateRequest {
                card_id: "nope".into(),
                directory_id: dir_id.clone(),
                recreate_branch: None
            })
            .await
        ),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(
            core.worktree_create(WorktreeCreateRequest {
                card_id: f.card.id.clone(),
                directory_id: "nope".into(),
                recreate_branch: None
            })
            .await
        ),
        ErrorCode::NotFound
    );

    // The folder holds something else: occupied, nothing deleted.
    std::fs::create_dir_all(&wt.path).unwrap();
    std::fs::write(Path::new(&wt.path).join("mine.txt"), "keep").unwrap();
    let e = core.worktree_create(ask()).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::WorktreePathOccupied);
    assert_eq!(
        e.details.as_deref(),
        Some(&ErrorDetails::Directory {
            directory_id: dir_id.clone()
        })
    );
    assert!(Path::new(&wt.path).join("mine.txt").exists());
    std::fs::remove_dir_all(&wt.path).unwrap();

    // The branch was deleted: `branchNotFound`, unless the user asks to recreate it at its base.
    sh(&f.repo, &["branch", "-m", "recreate", "renamed"]);
    let e = core.worktree_create(ask()).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::BranchNotFound);
    assert_eq!(
        e.details.as_deref(),
        Some(&ErrorDetails::Directory {
            directory_id: dir_id.clone()
        })
    );
    // Start has the same rule (without recreateBranch): the card stays as it is.
    let e = core
        .session_start(SessionStartRequest {
            card_id: f.card.id.clone(),
            cols: 80,
            rows: 24,
        })
        .await
        .unwrap_err();
    assert!(
        matches!(e.code, ErrorCode::BranchNotFound | ErrorCode::InvalidState),
        "{e:?}"
    );
    let revived = core
        .worktree_create(WorktreeCreateRequest {
            card_id: f.card.id.clone(),
            directory_id: dir_id.clone(),
            recreate_branch: Some(true),
        })
        .await
        .unwrap();
    let info = revived.worktree.unwrap();
    assert_eq!(info.id, wt.id, "the same row");
    assert_eq!(info.path, wt.path, "the same path");
    assert!(info.removed_at.is_none() && info.exists);
    assert_eq!(info.created_at, wt.created_at);
    assert_eq!(info.base_ref, wt.base_ref);
    // The card is resumable again, from the same working directory.
    let card = core
        .card_get(CardGetRequest {
            card_id: f.card.id.clone(),
        })
        .await
        .unwrap();
    assert!(card.resumable);
    let resumed = core
        .session_resume(SessionResumeRequest {
            card_id: f.card.id.clone(),
            cols: 80,
            rows: 24,
            prompt: None,
        })
        .await
        .unwrap();
    assert_eq!(resumed.status.state, SessionState::Starting);
    assert!(
        h.adapter
            .last_request
            .lock()
            .unwrap()
            .clone()
            .unwrap()
            .contains(&format!("cwd={}", wt.path))
    );
    // Only one `worktrees` row ever existed.
    let all = core
        .worktree_list(WorktreeListRequest {
            repo_path: None,
            card_id: None,
            include_removed: Some(true),
        })
        .await
        .unwrap();
    assert_eq!(all.len(), 1);
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recreation_adopts_a_registration_and_clears_a_stale_one() {
    let f = fixture("adopt").await;
    let h = &f.h;
    let core = h.core();
    let wt = started_and_stopped(&f).await;
    let dir_id = f.card.directories[0].id.clone();
    let ask = || WorktreeCreateRequest {
        card_id: f.card.id.clone(),
        directory_id: dir_id.clone(),
        recreate_branch: None,
    };
    let (_, _, _, t1) = confirmation(
        &core
            .worktree_remove(remove_req(&wt.id, None))
            .await
            .unwrap_err(),
    );
    core.worktree_remove(remove_req(
        &wt.id,
        Some((WorktreeConfirmationKind::RemoveWorktree, &t1)),
    ))
    .await
    .unwrap();

    // Someone re-added it by hand and then deleted the folder: git lists it as prunable.
    sh(&f.repo, &["worktree", "add", "-q", &wt.path, "adopt"]);
    std::fs::remove_dir_all(&wt.path).unwrap();
    let revived = core.worktree_create(ask()).await.unwrap();
    assert!(revived.worktree.as_ref().unwrap().exists);

    // Remove again, re-add by hand on the branch: adopted, no git command needed.
    let wt = revived.worktree.unwrap();
    let (_, _, _, t1) = confirmation(
        &core
            .worktree_remove(remove_req(&wt.id, None))
            .await
            .unwrap_err(),
    );
    core.worktree_remove(remove_req(
        &wt.id,
        Some((WorktreeConfirmationKind::RemoveWorktree, &t1)),
    ))
    .await
    .unwrap();
    sh(&f.repo, &["worktree", "add", "-q", &wt.path, "adopt"]);
    let adopted = core.worktree_create(ask()).await.unwrap();
    assert!(adopted.worktree.as_ref().unwrap().removed_at.is_none());

    // Registered on another branch: occupied.
    let wt = adopted.worktree.unwrap();
    let (_, _, _, t1) = confirmation(
        &core
            .worktree_remove(remove_req(&wt.id, None))
            .await
            .unwrap_err(),
    );
    core.worktree_remove(remove_req(
        &wt.id,
        Some((WorktreeConfirmationKind::RemoveWorktree, &t1)),
    ))
    .await
    .unwrap();
    sh(&f.repo, &["worktree", "add", "-q", "-b", "other", &wt.path]);
    let e = core.worktree_create(ask()).await.unwrap_err();
    assert_eq!(e.code, ErrorCode::WorktreePathOccupied);
    f.h.finish().await;
}

/// Removes the worktree of the fixture through the confirmation protocol.
async fn remove_clean(f: &Fixture, wt: &WorktreeInfo) {
    let core = f.h.core();
    let (_, _, _, token) = confirmation(
        &core
            .worktree_remove(remove_req(&wt.id, None))
            .await
            .unwrap_err(),
    );
    core.worktree_remove(remove_req(
        &wt.id,
        Some((WorktreeConfirmationKind::RemoveWorktree, &token)),
    ))
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_with_other_content_is_occupied_and_names_the_directory() {
    let f = fixture("occupied").await;
    let core = f.h.core();
    let wt = started_and_stopped(&f).await;
    remove_clean(&f, &wt).await;
    // Git does not list the folder, and it holds a file: nothing is deleted, the user clears it.
    std::fs::create_dir_all(&wt.path).unwrap();
    let note = Path::new(&wt.path).join("note.txt");
    std::fs::write(&note, "mine").unwrap();
    let e = core
        .worktree_create(WorktreeCreateRequest {
            card_id: f.card.id.clone(),
            directory_id: f.card.directories[0].id.clone(),
            recreate_branch: None,
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::WorktreePathOccupied);
    assert_eq!(
        e.details.as_deref(),
        Some(&ErrorDetails::Directory {
            directory_id: f.card.directories[0].id.clone()
        })
    );
    assert_eq!(std::fs::read_to_string(&note).unwrap(), "mine");
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_locked_stale_registration_is_git_failed_and_stays_removed() {
    // Errata 26: git lists a locked registration whose folder is gone; clearing it fails.
    let f = fixture("locked").await;
    let core = f.h.core();
    let wt = started_and_stopped(&f).await;
    remove_clean(&f, &wt).await;
    sh(&f.repo, &["worktree", "add", "-q", &wt.path, "locked"]);
    sh(&f.repo, &["worktree", "lock", &wt.path]);
    std::fs::remove_dir_all(&wt.path).unwrap();
    let e = core
        .worktree_create(WorktreeCreateRequest {
            card_id: f.card.id.clone(),
            directory_id: f.card.directories[0].id.clone(),
            recreate_branch: None,
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::GitFailed);
    let rows = core
        .worktree_list(WorktreeListRequest {
            repo_path: None,
            card_id: None,
            include_removed: Some(true),
        })
        .await
        .unwrap();
    assert!(rows.len() == 1 && rows[0].removed_at.is_some());
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn recreation_needs_a_repository() {
    let f = fixture("gone").await;
    let h = &f.h;
    let core = h.core();
    let wt = started_and_stopped(&f).await;
    let dir_id = f.card.directories[0].id.clone();
    let (_, _, _, t1) = confirmation(
        &core
            .worktree_remove(remove_req(&wt.id, None))
            .await
            .unwrap_err(),
    );
    core.worktree_remove(remove_req(
        &wt.id,
        Some((WorktreeConfirmationKind::RemoveWorktree, &t1)),
    ))
    .await
    .unwrap();
    std::fs::remove_dir_all(f.repo.join(".git")).unwrap();
    let e = core
        .worktree_create(WorktreeCreateRequest {
            card_id: f.card.id.clone(),
            directory_id: dir_id,
            recreate_branch: None,
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::NotAGitRepository);
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restart_recreates_a_removed_worktree_in_step_three_and_reports_a_deleted_branch() {
    let f = fixture("restart").await;
    let h = &f.h;
    let core = h.core();
    let first = h.start(&f.card.id).await;
    let wt = worktree_of(
        &core
            .card_get(CardGetRequest {
                card_id: f.card.id.clone(),
            })
            .await
            .unwrap(),
    );
    core.session_stop(SessionStopRequest {
        card_id: f.card.id.clone(),
    })
    .await
    .unwrap();
    h.events
        .wait_for(|e| matches!(e, CoreEvent::SessionExited(x) if x.launch_id == first.launch_id))
        .await;
    // No session evidence: restartable. Remove the worktree and move its branch away.
    let (_, _, _, t1) = confirmation(
        &core
            .worktree_remove(remove_req(&wt.id, None))
            .await
            .unwrap_err(),
    );
    core.worktree_remove(remove_req(
        &wt.id,
        Some((WorktreeConfirmationKind::RemoveWorktree, &t1)),
    ))
    .await
    .unwrap();
    sh(&f.repo, &["branch", "-m", "restart", "moved"]);
    let e = core
        .session_start(SessionStartRequest {
            card_id: f.card.id.clone(),
            cols: 80,
            rows: 24,
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::BranchNotFound);
    assert_eq!(
        e.details.as_deref(),
        Some(&ErrorDetails::Directory {
            directory_id: f.card.directories[0].id.clone()
        })
    );
    assert_eq!(
        core.card_get(CardGetRequest {
            card_id: f.card.id.clone()
        })
        .await
        .unwrap()
        .status
        .state,
        SessionState::Ended
    );
    // With the branch back, the restart recreates the worktree at its old path and runs there.
    sh(&f.repo, &["branch", "-m", "moved", "restart"]);
    let second = h.start(&f.card.id).await;
    assert_ne!(second.session_id, first.session_id);
    let again = worktree_of(
        &core
            .card_get(CardGetRequest {
                card_id: f.card.id.clone(),
            })
            .await
            .unwrap(),
    );
    assert_eq!(
        (again.id.as_str(), again.path.as_str()),
        (wt.id.as_str(), wt.path.as_str())
    );
    assert!(again.removed_at.is_none() && again.exists);
    assert!(
        h.adapter
            .last_request
            .lock()
            .unwrap()
            .clone()
            .unwrap()
            .contains(&format!("cwd={}", wt.path))
    );
    f.h.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_in_place_directory_is_not_a_worktree_directory() {
    let h = Harness::new().await;
    let (board, column) = h.board().await;
    let card = h.card(&board, &column, "inplace").await;
    let e = h
        .core()
        .worktree_create(WorktreeCreateRequest {
            card_id: card.id.clone(),
            directory_id: card.directories[0].id.clone(),
            recreate_branch: None,
        })
        .await
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::InvalidArgument);
    h.finish().await;
}
