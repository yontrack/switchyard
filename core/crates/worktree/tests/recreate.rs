//! Recreating a removed worktree: every case of the procedure in `commands.md` section 4.9,
//! against real repositories. The rule throughout: never `-f`, never delete, move or
//! overwrite a folder git does not list.

mod common;

use std::path::{Path, PathBuf};

use common::{Fixture, same};
use switchyard_worktree::{
    CreateWorktree, RecreateWorktree, Recreated, WorktreeError, WorktreeOps, recreate,
};

struct Setup {
    f: Fixture,
    repo: PathBuf,
    /// The folder of the removed worktree (the row's `path`).
    wt: PathBuf,
    /// The commit the branch was created at (the row's `base_ref`).
    base: String,
    /// The branch's tip after the work done in the worktree.
    tip: String,
}

/// A repository with a worktree on `feature` at `<tmp>/wt`, one commit made in it, then
/// removed with `git worktree remove` (the branch stays).
fn removed_worktree() -> Setup {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let wt = f.path("data/worktrees/repo-1234abcd/feature");
    let created = f
        .ops
        .create(&CreateWorktree {
            repo_root: repo.clone(),
            path: wt.clone(),
            branch: "feature".into(),
            base_ref: None,
            existing_branch: false,
        })
        .unwrap();
    f.commit_file(&wt, "work.txt", "done\n");
    let tip = f.head(&wt);
    f.ops.remove(&repo, &wt, false).unwrap();
    assert!(!wt.exists());
    Setup {
        base: created.base_commit,
        tip,
        f,
        repo,
        wt,
    }
}

fn request(s: &Setup) -> RecreateWorktree {
    RecreateWorktree {
        repo_root: s.repo.clone(),
        path: s.wt.clone(),
        branch: "feature".into(),
        base_ref: Some(s.base.clone()),
        recreate_branch: false,
    }
}

fn listed_at(s: &Setup, path: &Path) -> Option<switchyard_worktree::GitWorktree> {
    s.f.ops
        .list(&s.repo)
        .unwrap()
        .into_iter()
        .find(|w| same(&w.path, path))
}

// ----- the normal case -----

#[test]
fn a_removed_worktree_comes_back_at_the_same_path_on_the_kept_branch() {
    let s = removed_worktree();
    let out = recreate(&s.f.ops, &request(&s)).unwrap();
    match out {
        Recreated::Added(created) => {
            assert_eq!(created.path, s.wt);
            assert_eq!(created.branch, "feature");
            assert_eq!(created.base_commit, s.tip, "the branch's work is there");
        }
        other => panic!("{other:?}"),
    }
    assert!(s.wt.join("work.txt").is_file());
    assert_eq!(
        s.f.git(&s.wt, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "feature"
    );
    let w = listed_at(&s, &s.wt).expect("listed again");
    assert_eq!(w.branch.as_deref(), Some("feature"));
    assert!(!w.prunable);
    // Only the worktree changed: no new branch.
    assert_eq!(s.f.branches(&s.repo).len(), 2);
}

#[test]
fn removing_dirty_work_with_force_loses_it_but_the_commits_come_back() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let wt = f.path("wt");
    f.ops
        .create(&CreateWorktree {
            repo_root: repo.clone(),
            path: wt.clone(),
            branch: "feature".into(),
            base_ref: None,
            existing_branch: false,
        })
        .unwrap();
    f.commit_file(&wt, "committed.txt", "c\n");
    std::fs::write(wt.join("uncommitted.txt"), "u\n").unwrap();
    f.ops.remove(&repo, &wt, true).unwrap();
    let req = RecreateWorktree {
        repo_root: repo.clone(),
        path: wt.clone(),
        branch: "feature".into(),
        base_ref: None,
        recreate_branch: false,
    };
    assert!(matches!(recreate(&f.ops, &req), Ok(Recreated::Added(_))));
    assert!(wt.join("committed.txt").is_file());
    assert!(!wt.join("uncommitted.txt").exists());
    assert!(!f.ops.status(&wt).unwrap().dirty);
}

#[test]
fn an_empty_folder_at_the_path_is_fine() {
    let s = removed_worktree();
    std::fs::create_dir_all(&s.wt).unwrap();
    assert!(matches!(
        recreate(&s.f.ops, &request(&s)),
        Ok(Recreated::Added(_))
    ));
    assert!(s.wt.join("work.txt").is_file());
}

// ----- step 1: the repository -----

#[test]
fn a_repository_that_is_gone_is_not_a_repository() {
    let s = removed_worktree();
    let mut req = request(&s);
    req.repo_root = s.f.path("plain");
    std::fs::create_dir_all(&req.repo_root).unwrap();
    assert!(matches!(
        recreate(&s.f.ops, &req),
        Err(WorktreeError::NotARepository)
    ));
    req.repo_root = s.f.path("missing");
    assert!(matches!(
        recreate(&s.f.ops, &req),
        Err(WorktreeError::NotARepository)
    ));
    assert!(!s.wt.exists());
}

// ----- step 2: the branch -----

#[test]
fn a_deleted_branch_is_branch_not_found_and_nothing_changes() {
    let s = removed_worktree();
    s.f.git(&s.repo, &["branch", "-D", "feature"]);
    let before = s.f.branches(&s.repo);
    assert!(matches!(
        recreate(&s.f.ops, &request(&s)),
        Err(WorktreeError::BranchNotFound)
    ));
    assert!(!s.wt.exists());
    assert_eq!(s.f.branches(&s.repo), before);
}

#[test]
fn a_deleted_branch_is_created_anew_at_its_recorded_base_when_asked() {
    let s = removed_worktree();
    s.f.git(&s.repo, &["branch", "-D", "feature"]);
    // The base moved on in the meantime: the branch must come back at the recorded commit.
    s.f.commit_file(&s.repo, "later", "l\n");
    let mut req = request(&s);
    req.recreate_branch = true;
    match recreate(&s.f.ops, &req).unwrap() {
        Recreated::Added(created) => assert_eq!(created.base_commit, s.base),
        other => panic!("{other:?}"),
    }
    assert!(s.f.branches(&s.repo).contains(&"feature".to_owned()));
    assert_eq!(s.f.head(&s.wt), s.base);
    assert!(
        !s.wt.join("work.txt").exists(),
        "the lost commits are not resurrected"
    );
}

#[test]
fn recreate_branch_is_ignored_when_the_branch_exists() {
    let s = removed_worktree();
    let mut req = request(&s);
    req.recreate_branch = true;
    req.base_ref = Some(s.base.clone());
    match recreate(&s.f.ops, &req).unwrap() {
        Recreated::Added(created) => {
            assert_eq!(created.base_commit, s.tip, "not reset to the base")
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_recorded_base_that_no_longer_exists_is_a_git_error_and_nothing_changes() {
    let s = removed_worktree();
    s.f.git(&s.repo, &["branch", "-D", "feature"]);
    let mut req = request(&s);
    req.recreate_branch = true;
    req.base_ref = Some("0123456789012345678901234567890123456789".into());
    assert!(matches!(
        recreate(&s.f.ops, &req),
        Err(WorktreeError::Git { .. })
    ));
    assert!(!s.wt.exists());
    assert!(!s.f.branches(&s.repo).contains(&"feature".to_owned()));
}

#[test]
fn the_branch_is_checked_before_the_path() {
    let s = removed_worktree();
    s.f.git(&s.repo, &["branch", "-D", "feature"]);
    std::fs::create_dir_all(&s.wt).unwrap();
    std::fs::write(s.wt.join("other.txt"), "x").unwrap();
    assert!(matches!(
        recreate(&s.f.ops, &request(&s)),
        Err(WorktreeError::BranchNotFound)
    ));
}

// ----- step 3: the path, git lists it -----

#[test]
fn a_worktree_someone_re_added_by_hand_is_adopted_without_changing_anything() {
    let s = removed_worktree();
    s.f.git(
        &s.repo,
        &["worktree", "add", "-q", s.wt.to_str().unwrap(), "feature"],
    );
    std::fs::write(s.wt.join("scratch.txt"), "in progress").unwrap();
    match recreate(&s.f.ops, &request(&s)).unwrap() {
        Recreated::Adopted(w) => {
            assert!(same(&w.path, &s.wt));
            assert_eq!(w.branch.as_deref(), Some("feature"));
            assert_eq!(w.head.as_deref(), Some(s.tip.as_str()));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(
        std::fs::read_to_string(s.wt.join("scratch.txt")).unwrap(),
        "in progress"
    );
}

#[test]
fn a_worktree_on_another_branch_at_the_path_is_occupied() {
    let s = removed_worktree();
    s.f.git(
        &s.repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "other",
            s.wt.to_str().unwrap(),
        ],
    );
    assert!(matches!(
        recreate(&s.f.ops, &request(&s)),
        Err(WorktreeError::PathTaken)
    ));
    assert_eq!(
        s.f.git(&s.wt, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "other"
    );
}

#[test]
fn a_detached_worktree_at_the_path_is_occupied() {
    let s = removed_worktree();
    s.f.git(
        &s.repo,
        &["worktree", "add", "-q", "--detach", s.wt.to_str().unwrap()],
    );
    assert!(matches!(
        recreate(&s.f.ops, &request(&s)),
        Err(WorktreeError::PathTaken)
    ));
    assert!(s.wt.join("README").exists());
}

#[test]
fn the_branch_checked_out_in_another_worktree_is_a_git_error_never_forced() {
    let s = removed_worktree();
    let elsewhere = s.f.path("elsewhere");
    s.f.git(
        &s.repo,
        &[
            "worktree",
            "add",
            "-q",
            elsewhere.to_str().unwrap(),
            "feature",
        ],
    );
    assert!(matches!(
        recreate(&s.f.ops, &request(&s)),
        Err(WorktreeError::Git { .. })
    ));
    assert!(!s.wt.exists());
    assert!(
        elsewhere.join("README").exists(),
        "the other worktree is untouched"
    );
    assert!(listed_at(&s, &elsewhere).is_some());
}

// ----- step 3: a stale registration -----

#[test]
fn a_stale_registration_is_cleared_and_the_worktree_re_added() {
    let s = removed_worktree();
    // The folder was re-added by hand, then deleted from disk: registered, folder missing.
    s.f.git(
        &s.repo,
        &["worktree", "add", "-q", s.wt.to_str().unwrap(), "feature"],
    );
    std::fs::remove_dir_all(&s.wt).unwrap();
    assert!(listed_at(&s, &s.wt).unwrap().prunable);
    assert!(matches!(
        recreate(&s.f.ops, &request(&s)),
        Ok(Recreated::Added(_))
    ));
    let w = listed_at(&s, &s.wt).unwrap();
    assert!(!w.prunable);
    assert_eq!(w.branch.as_deref(), Some("feature"));
    assert!(s.wt.join("work.txt").is_file());
    let ours =
        s.f.ops
            .list(&s.repo)
            .unwrap()
            .iter()
            .filter(|w| same(&w.path, &s.wt))
            .count();
    assert_eq!(ours, 1, "one registration, not two");
}

#[test]
fn a_locked_stale_registration_is_a_git_error_and_stays_registered() {
    let s = removed_worktree();
    s.f.git(
        &s.repo,
        &["worktree", "add", "-q", s.wt.to_str().unwrap(), "feature"],
    );
    s.f.git(&s.repo, &["worktree", "lock", s.wt.to_str().unwrap()]);
    std::fs::remove_dir_all(&s.wt).unwrap();
    assert!(matches!(
        recreate(&s.f.ops, &request(&s)),
        Err(WorktreeError::Git { .. })
    ));
    assert!(!s.wt.exists());
    assert!(
        listed_at(&s, &s.wt).is_some(),
        "still registered, still locked"
    );
}

// ----- step 3: git does not list the path -----

#[test]
fn a_non_empty_folder_git_does_not_list_is_occupied_and_untouched() {
    let s = removed_worktree();
    std::fs::create_dir_all(s.wt.join("sub")).unwrap();
    std::fs::write(s.wt.join("sub/precious.txt"), "do not delete").unwrap();
    std::fs::write(s.wt.join("top.txt"), "nor this").unwrap();
    assert!(matches!(
        recreate(&s.f.ops, &request(&s)),
        Err(WorktreeError::PathTaken)
    ));
    assert_eq!(
        std::fs::read_to_string(s.wt.join("sub/precious.txt")).unwrap(),
        "do not delete"
    );
    assert_eq!(
        std::fs::read_to_string(s.wt.join("top.txt")).unwrap(),
        "nor this"
    );
    assert!(listed_at(&s, &s.wt).is_none());
}

#[test]
fn a_folder_with_a_dot_git_file_that_git_no_longer_knows_is_occupied() {
    // The folder is a former worktree whose registration was pruned: it still holds the old
    // checkout and a `.git` file pointing at a registration that is gone.
    let s = removed_worktree();
    s.f.git(
        &s.repo,
        &["worktree", "add", "-q", s.wt.to_str().unwrap(), "feature"],
    );
    std::fs::remove_dir_all(s.repo.join(".git/worktrees")).unwrap();
    assert!(s.wt.join(".git").is_file());
    assert!(listed_at(&s, &s.wt).is_none());
    assert!(matches!(
        recreate(&s.f.ops, &request(&s)),
        Err(WorktreeError::PathTaken)
    ));
    assert!(s.wt.join("work.txt").is_file(), "nothing was deleted");
}

#[test]
fn a_file_at_the_path_is_occupied_and_untouched() {
    let s = removed_worktree();
    std::fs::create_dir_all(s.wt.parent().unwrap()).unwrap();
    std::fs::write(&s.wt, "i am a file").unwrap();
    assert!(matches!(
        recreate(&s.f.ops, &request(&s)),
        Err(WorktreeError::PathTaken)
    ));
    assert_eq!(std::fs::read_to_string(&s.wt).unwrap(), "i am a file");
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_at_the_path_is_occupied_even_when_it_points_at_an_empty_folder() {
    let s = removed_worktree();
    let target = s.f.path("link-target");
    std::fs::create_dir_all(&target).unwrap();
    std::fs::create_dir_all(s.wt.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&target, &s.wt).unwrap();
    assert!(matches!(
        recreate(&s.f.ops, &request(&s)),
        Err(WorktreeError::PathTaken)
    ));
    assert!(s.wt.symlink_metadata().unwrap().file_type().is_symlink());
    assert_eq!(
        std::fs::read_dir(&target).unwrap().count(),
        0,
        "nothing was checked out into it"
    );
}

#[test]
fn recreating_twice_adopts_the_second_time() {
    let s = removed_worktree();
    assert!(matches!(
        recreate(&s.f.ops, &request(&s)),
        Ok(Recreated::Added(_))
    ));
    assert!(matches!(
        recreate(&s.f.ops, &request(&s)),
        Ok(Recreated::Adopted(_))
    ));
}

#[test]
fn the_main_checkout_is_never_adopted_for_another_branch() {
    let s = removed_worktree();
    let mut req = request(&s);
    req.path = s.repo.clone();
    assert!(matches!(
        recreate(&s.f.ops, &req),
        Err(WorktreeError::PathTaken)
    ));
}

// ----- after the whole cycle -----

#[test]
fn remove_and_recreate_can_repeat() {
    let s = removed_worktree();
    for round in 0..3 {
        assert!(
            matches!(recreate(&s.f.ops, &request(&s)), Ok(Recreated::Added(_))),
            "{round}"
        );
        assert!(s.wt.join("work.txt").is_file());
        s.f.ops.remove(&s.repo, &s.wt, false).unwrap();
        assert!(!s.wt.exists());
    }
    assert_eq!(s.f.git(&s.repo, &["rev-parse", "feature"]), s.tip);
}
