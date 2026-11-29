//! `GitWorktreeOps` against throwaway repositories: every row of the command table of
//! `adapter.md` section 8.

mod common;

use common::{Fixture, same};
use switchyard_worktree::{
    CreateWorktree, GitWorktreeOps, WorktreeError, WorktreeOps, worktree_path,
};

fn create_req(repo: &std::path::Path, path: std::path::PathBuf, branch: &str) -> CreateWorktree {
    CreateWorktree {
        repo_root: repo.to_path_buf(),
        path,
        branch: branch.to_owned(),
        base_ref: None,
        existing_branch: false,
    }
}

// ----- inspect -----

#[test]
fn inspect_outside_a_repository_reports_nothing() {
    let f = Fixture::new();
    let plain = f.path("plain");
    std::fs::create_dir_all(&plain).unwrap();
    let info = f.ops.inspect(&plain).unwrap();
    assert_eq!(info.git_root, None);
    assert_eq!(info.main_root, None);
    assert_eq!(info.current_branch, None);
    assert!(!info.is_worktree);
    // A missing path and a file are not repositories either.
    assert_eq!(f.ops.inspect(&f.path("missing")).unwrap().git_root, None);
    std::fs::write(f.path("file"), "x").unwrap();
    assert_eq!(f.ops.inspect(&f.path("file")).unwrap().git_root, None);
}

#[test]
fn inspect_a_main_checkout_and_a_subdirectory_of_it() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let info = f.ops.inspect(&repo).unwrap();
    assert!(same(info.git_root.as_ref().unwrap(), &repo));
    assert!(same(info.main_root.as_ref().unwrap(), &repo));
    assert_eq!(info.current_branch.as_deref(), Some("main"));
    assert!(!info.is_worktree);

    let sub = repo.join("a").join("b");
    std::fs::create_dir_all(&sub).unwrap();
    let info = f.ops.inspect(&sub).unwrap();
    assert!(
        same(info.git_root.as_ref().unwrap(), &repo),
        "top of the checkout"
    );
    assert!(same(info.main_root.as_ref().unwrap(), &repo));
}

#[test]
fn inspect_a_linked_worktree_points_at_the_main_root() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let wt = f.path("wt");
    f.ops
        .create(&create_req(&repo, wt.clone(), "feature"))
        .unwrap();
    let info = f.ops.inspect(&wt).unwrap();
    assert!(info.is_worktree);
    assert!(same(info.git_root.as_ref().unwrap(), &wt), "its own folder");
    assert!(
        same(info.main_root.as_ref().unwrap(), &repo),
        "the main checkout"
    );
    assert_eq!(info.current_branch.as_deref(), Some("feature"));
}

#[test]
fn inspect_a_detached_head_and_a_repository_without_commits_have_no_branch() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let head = f.head(&repo);
    f.git(&repo, &["checkout", "-q", "--detach", &head]);
    let info = f.ops.inspect(&repo).unwrap();
    assert!(info.git_root.is_some());
    assert_eq!(info.current_branch, None);

    let unborn = f.path("unborn");
    std::fs::create_dir_all(&unborn).unwrap();
    f.git(&unborn, &["init", "-q", "-b", "main"]);
    let info = f.ops.inspect(&unborn).unwrap();
    assert!(info.git_root.is_some());
    assert_eq!(info.current_branch, None);
    assert!(!info.is_worktree);
}

#[test]
fn a_new_ops_resolves_git_on_the_path_and_builds_the_child_environment() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let path = std::env::var_os("PATH").unwrap();
    let parent = vec![
        ("HOME".into(), f.path("home").into_os_string()),
        // Not on the allowlist: must not reach git.
        ("GIT_DIR".into(), f.path("elsewhere").into_os_string()),
    ];
    let ops = GitWorktreeOps::new(&parent, &path).unwrap();
    assert!(ops.inspect(&repo).unwrap().git_root.is_some());
    let empty = std::ffi::OsString::new();
    assert!(matches!(
        GitWorktreeOps::new(&parent, &empty),
        Err(WorktreeError::Git {
            exit_code: None,
            ..
        })
    ));
}

// ----- create -----

#[test]
fn create_adds_a_worktree_on_a_new_branch_at_head() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let head = f.head(&repo);
    let wt = f.path("wt/nested/one");
    let created = f
        .ops
        .create(&create_req(&repo, wt.clone(), "feature"))
        .unwrap();
    assert_eq!(created.path, wt);
    assert_eq!(created.branch, "feature");
    assert_eq!(created.base_commit, head);
    assert!(
        wt.join("README").is_file(),
        "checked out, parent folders created"
    );
    assert_eq!(
        f.git(&wt, &["rev-parse", "--abbrev-ref", "HEAD"]),
        "feature"
    );
    assert!(f.branches(&repo).contains(&"feature".to_owned()));
}

#[test]
fn create_from_a_base_ref_uses_it_instead_of_head() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let first = f.head(&repo);
    f.git(&repo, &["tag", "v1"]);
    f.commit_file(&repo, "second", "2\n");
    assert_ne!(f.head(&repo), first);

    for (branch, base) in [("from-tag", "v1"), ("from-sha", first.as_str())] {
        let wt = f.path(&format!("wt-{branch}"));
        let mut req = create_req(&repo, wt.clone(), branch);
        req.base_ref = Some(base.to_owned());
        let created = f.ops.create(&req).unwrap();
        assert_eq!(created.base_commit, first, "{branch}");
        assert!(!wt.join("second").exists());
    }
}

#[test]
fn create_with_an_unknown_base_ref_is_a_git_error_and_changes_nothing() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let wt = f.path("wt");
    let mut req = create_req(&repo, wt.clone(), "feature");
    req.base_ref = Some("no-such-ref".into());
    match f.ops.create(&req) {
        Err(WorktreeError::Git {
            exit_code: Some(128),
            stderr_first_line,
        }) => {
            assert!(!stderr_first_line.is_empty());
        }
        other => panic!("{other:?}"),
    }
    assert!(!wt.exists());
    assert!(!f.branches(&repo).contains(&"feature".to_owned()));
    // Something git could read as an option is refused before git runs.
    req.base_ref = Some("--orphan".into());
    assert!(matches!(
        f.ops.create(&req),
        Err(WorktreeError::Git {
            exit_code: None,
            ..
        })
    ));
}

#[test]
fn create_refuses_an_invalid_branch_name() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    for bad in [
        "has space",
        "a..b",
        "-leading-dash",
        "--orphan",
        "@{-1}",
        "",
        "a//b",
        "trailing.",
        "end.lock",
        "tilde~1",
        "caret^",
        "colon:x",
        "star*",
        "question?",
        "back\\slash",
        "bracket[",
        "ctrl\u{1}",
        "@",
        "/leading-slash",
        "trailing-slash/",
    ] {
        let wt = f.path("wt-bad");
        assert!(
            matches!(
                f.ops.create(&create_req(&repo, wt.clone(), bad)),
                Err(WorktreeError::InvalidBranchName)
            ),
            "{bad:?}"
        );
        assert!(!wt.exists(), "{bad:?}");
    }
}

#[test]
fn create_refuses_an_existing_branch_and_does_not_touch_it() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    f.git(&repo, &["branch", "taken"]);
    let before = f.git(&repo, &["rev-parse", "taken"]);
    let wt = f.path("wt");
    assert!(matches!(
        f.ops.create(&create_req(&repo, wt.clone(), "taken")),
        Err(WorktreeError::BranchExists)
    ));
    assert!(matches!(
        f.ops.create(&create_req(&repo, wt.clone(), "main")),
        Err(WorktreeError::BranchExists)
    ));
    assert!(!wt.exists());
    assert_eq!(f.git(&repo, &["rev-parse", "taken"]), before);
}

#[test]
fn create_accepts_a_missing_or_an_empty_folder_and_refuses_anything_else() {
    let f = Fixture::new();
    let repo = f.repo("repo");

    let empty = f.path("empty-dir");
    std::fs::create_dir_all(&empty).unwrap();
    f.ops
        .create(&create_req(&repo, empty.clone(), "in-empty"))
        .unwrap();
    assert!(empty.join("README").exists());

    let full = f.path("full-dir");
    std::fs::create_dir_all(&full).unwrap();
    std::fs::write(full.join("keep.txt"), "mine").unwrap();
    assert!(matches!(
        f.ops.create(&create_req(&repo, full.clone(), "in-full")),
        Err(WorktreeError::PathTaken)
    ));
    assert_eq!(
        std::fs::read_to_string(full.join("keep.txt")).unwrap(),
        "mine"
    );
    assert!(
        !f.branches(&repo).contains(&"in-full".to_owned()),
        "no branch left behind"
    );

    let file = f.path("a-file");
    std::fs::write(&file, "mine").unwrap();
    assert!(matches!(
        f.ops.create(&create_req(&repo, file.clone(), "on-file")),
        Err(WorktreeError::PathTaken)
    ));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "mine");
}

#[test]
fn create_outside_a_repository_is_not_a_repository() {
    let f = Fixture::new();
    let plain = f.path("plain");
    std::fs::create_dir_all(&plain).unwrap();
    assert!(matches!(
        f.ops.create(&create_req(&plain, f.path("wt"), "x")),
        Err(WorktreeError::NotARepository)
    ));
    assert!(matches!(
        f.ops
            .create(&create_req(&f.path("missing"), f.path("wt"), "x")),
        Err(WorktreeError::NotARepository)
    ));
}

#[test]
fn create_on_an_existing_branch_re_adds_it_and_never_creates_one() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    f.git(&repo, &["branch", "kept"]);
    f.git(&repo, &["checkout", "-q", "kept"]);
    f.commit_file(&repo, "on-kept", "k\n");
    f.git(&repo, &["checkout", "-q", "main"]);
    let kept_head = f.git(&repo, &["rev-parse", "kept"]);

    let wt = f.path("wt");
    let mut req = create_req(&repo, wt.clone(), "kept");
    req.existing_branch = true;
    let created = f.ops.create(&req).unwrap();
    assert_eq!(created.base_commit, kept_head);
    assert!(wt.join("on-kept").is_file());
    assert_eq!(f.branches(&repo).len(), 2, "no branch was created");

    // The branch is now checked out: a second worktree on it is a git error (no -f).
    let other = f.path("wt2");
    let mut again = create_req(&repo, other.clone(), "kept");
    again.existing_branch = true;
    assert!(matches!(
        f.ops.create(&again),
        Err(WorktreeError::Git { .. })
    ));
    assert!(!other.exists());

    // A branch that does not exist is `BranchNotFound`, not a new branch.
    let mut missing = create_req(&repo, f.path("wt3"), "never-was");
    missing.existing_branch = true;
    assert!(matches!(
        f.ops.create(&missing),
        Err(WorktreeError::BranchNotFound)
    ));
    assert!(!f.branches(&repo).contains(&"never-was".to_owned()));
}

#[test]
fn create_with_a_slash_in_the_branch_and_the_contract_path() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let worktrees_dir = f.path("data/worktrees");
    let branch = "switchyard/fix-login-1a2b3c";
    let wt = worktree_path(&worktrees_dir, &repo, branch, &|_| false);
    assert_eq!(wt.file_name().unwrap(), "switchyard-fix-login-1a2b3c");
    let created = f
        .ops
        .create(&create_req(&repo, wt.clone(), branch))
        .unwrap();
    assert_eq!(created.branch, branch);
    assert!(wt.join("README").is_file());
    assert!(f.branches(&repo).contains(&branch.to_owned()));
    // The next worktree for the same slug gets the suffix.
    let wt2 = worktree_path(&worktrees_dir, &repo, "switchyard-fix-login-1a2b3c", &|p| {
        p == wt
    });
    assert_eq!(wt2.file_name().unwrap(), "switchyard-fix-login-1a2b3c-2");
}

/// Git on Windows cannot make refs whose names hold `<>|"` or are reserved device names, so
/// these run where the file system allows them. The folder names are covered everywhere by
/// the unit tests of `worktree_path`.
#[cfg(unix)]
#[test]
fn create_with_windows_reserved_characters_and_names_in_the_branch() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let dir = f.path("data/worktrees");
    for branch in [
        "feat/a<b>|c\"d",
        "con",
        "aux.txt",
        "COM1",
        "nul",
        "feature/con",
        ".dotted",
    ] {
        let wt = worktree_path(&dir, &repo, branch, &|_| false);
        let name = wt.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            !name.contains(['<', '>', '"', '|', '/', '\\']),
            "{branch:?} -> {name}"
        );
        match f.ops.create(&create_req(&repo, wt.clone(), branch)) {
            Ok(created) => {
                assert!(wt.join("README").is_file(), "{branch:?}");
                assert_eq!(created.branch, branch);
            }
            // git refuses this name on this platform's file system: not ours to override.
            Err(WorktreeError::InvalidBranchName) => {}
            Err(e) => panic!("{branch:?}: {e}"),
        }
    }
    // A directory where nothing was created, so no `-2` suffix.
    let fresh = f.path("other/worktrees");
    let name = |b: &str| {
        worktree_path(&fresh, &repo, b, &|_| false)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    };
    assert_eq!(name("con"), "_con");
    assert_eq!(name("COM1"), "_COM1");
    assert_eq!(name("aux.txt"), "_aux.txt");
    assert_eq!(name("feat/a<b>|c\"d"), "feat-a-b--c-d");
}

// ----- list -----

#[test]
fn list_reports_the_main_checkout_and_each_linked_worktree() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let list = f.ops.list(&repo).unwrap();
    assert_eq!(list.len(), 1);
    assert!(same(&list[0].path, &repo));
    assert_eq!(list[0].branch.as_deref(), Some("main"));
    assert_eq!(list[0].head.as_deref(), Some(f.head(&repo).as_str()));
    assert!(!list[0].prunable);

    let with_space = f.path("wt with space");
    f.ops
        .create(&create_req(&repo, with_space.clone(), "feat/sl-ash"))
        .unwrap();
    let list = f.ops.list(&repo).unwrap();
    assert_eq!(list.len(), 2);
    let linked = list.iter().find(|w| same(&w.path, &with_space)).unwrap();
    assert_eq!(
        linked.branch.as_deref(),
        Some("feat/sl-ash"),
        "short name, slash kept"
    );
    assert!(!linked.prunable);
    // Listing from the linked worktree gives the same set.
    assert_eq!(f.ops.list(&with_space).unwrap().len(), 2);
}

#[test]
fn list_marks_a_worktree_whose_folder_is_gone_as_prunable() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let wt = f.path("wt");
    f.ops
        .create(&create_req(&repo, wt.clone(), "feature"))
        .unwrap();
    std::fs::remove_dir_all(&wt).unwrap();
    let list = f.ops.list(&repo).unwrap();
    let gone = list
        .iter()
        .find(|w| same(&w.path, &wt))
        .expect("still registered");
    assert!(gone.prunable);
    assert!(!list[0].prunable, "the main checkout is not");
}

#[test]
fn list_shows_a_detached_worktree_without_a_branch() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let wt = f.path("wt");
    f.git(
        &repo,
        &["worktree", "add", "-q", "--detach", wt.to_str().unwrap()],
    );
    let list = f.ops.list(&repo).unwrap();
    let w = list.iter().find(|w| same(&w.path, &wt)).unwrap();
    assert_eq!(w.branch, None);
    assert!(w.head.is_some());
}

#[test]
fn list_in_a_repository_without_commits_and_outside_one() {
    let f = Fixture::new();
    let unborn = f.path("unborn");
    std::fs::create_dir_all(&unborn).unwrap();
    f.git(&unborn, &["init", "-q", "-b", "main"]);
    let list = f.ops.list(&unborn).unwrap();
    assert_eq!(list.len(), 1);

    let plain = f.path("plain");
    std::fs::create_dir_all(&plain).unwrap();
    assert!(matches!(
        f.ops.list(&plain),
        Err(WorktreeError::NotARepository)
    ));
    assert!(matches!(
        f.ops.list(&f.path("missing")),
        Err(WorktreeError::NotARepository)
    ));
}

// ----- branch_exists -----

#[test]
fn branch_exists_answers_true_false_and_not_a_repository() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    f.git(&repo, &["branch", "feat/x"]);
    f.git(&repo, &["tag", "only-a-tag"]);
    assert!(f.ops.branch_exists(&repo, "main").unwrap());
    assert!(f.ops.branch_exists(&repo, "feat/x").unwrap());
    assert!(!f.ops.branch_exists(&repo, "nope").unwrap());
    assert!(
        !f.ops.branch_exists(&repo, "feat").unwrap(),
        "a folder of refs is not a branch"
    );
    assert!(
        !f.ops.branch_exists(&repo, "only-a-tag").unwrap(),
        "refs/heads only"
    );
    assert!(!f.ops.branch_exists(&repo, "has space").unwrap());
    assert!(!f.ops.branch_exists(&repo, "-x").unwrap());
    assert!(!f.ops.branch_exists(&repo, "@{-1}").unwrap());

    let plain = f.path("plain");
    std::fs::create_dir_all(&plain).unwrap();
    assert!(matches!(
        f.ops.branch_exists(&plain, "main"),
        Err(WorktreeError::NotARepository)
    ));
}

// ----- status -----

#[test]
fn status_of_a_clean_worktree() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let wt = f.path("wt");
    f.ops
        .create(&create_req(&repo, wt.clone(), "feature"))
        .unwrap();
    let s = f.ops.status(&wt).unwrap();
    assert!(s.exists && !s.dirty);
    assert_eq!(s.changed_files, 0);
    assert_eq!(s.branch.as_deref(), Some("feature"));
}

#[test]
fn status_sees_modified_staged_and_untracked_files() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let wt = f.path("wt");
    f.ops
        .create(&create_req(&repo, wt.clone(), "feature"))
        .unwrap();

    // Modified, not staged.
    std::fs::write(wt.join("README"), "changed\n").unwrap();
    let s = f.ops.status(&wt).unwrap();
    assert!(s.dirty);
    assert_eq!(s.changed_files, 1);
    f.git(&wt, &["checkout", "-q", "--", "README"]);
    assert!(!f.ops.status(&wt).unwrap().dirty);

    // Staged only.
    std::fs::write(wt.join("staged.txt"), "s\n").unwrap();
    f.git(&wt, &["add", "staged.txt"]);
    let s = f.ops.status(&wt).unwrap();
    assert!(s.dirty);
    assert_eq!(s.changed_files, 1);
    f.git(&wt, &["reset", "-q", "--hard"]);
    assert!(!f.ops.status(&wt).unwrap().dirty);

    // Untracked only.
    std::fs::write(wt.join("untracked.txt"), "u\n").unwrap();
    let s = f.ops.status(&wt).unwrap();
    assert!(s.dirty);
    assert_eq!(s.changed_files, 1);
}

#[test]
fn status_counts_entries_not_files_inside_an_untracked_folder_and_renames_once() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let wt = f.path("wt");
    f.ops
        .create(&create_req(&repo, wt.clone(), "feature"))
        .unwrap();

    std::fs::create_dir_all(wt.join("newdir")).unwrap();
    std::fs::write(wt.join("newdir/a"), "a").unwrap();
    std::fs::write(wt.join("newdir/b"), "b").unwrap();
    assert_eq!(
        f.ops.status(&wt).unwrap().changed_files,
        1,
        "one untracked folder"
    );

    f.git(&wt, &["mv", "README", "RENAMED"]);
    // The staged rename is one entry; the untracked folder is another.
    assert_eq!(f.ops.status(&wt).unwrap().changed_files, 2);
}

#[test]
fn status_ignores_ignored_files_and_sees_a_deleted_tracked_file() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    f.commit_file(&repo, ".gitignore", "*.log\n");
    let wt = f.path("wt");
    f.ops
        .create(&create_req(&repo, wt.clone(), "feature"))
        .unwrap();
    std::fs::write(wt.join("debug.log"), "noise").unwrap();
    assert!(
        !f.ops.status(&wt).unwrap().dirty,
        "ignored files do not make it dirty"
    );
    std::fs::remove_file(wt.join("README")).unwrap();
    let s = f.ops.status(&wt).unwrap();
    assert!(s.dirty);
    assert_eq!(s.changed_files, 1);
}

#[test]
fn status_of_a_missing_folder_and_of_a_folder_that_is_not_a_worktree() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let wt = f.path("wt");
    f.ops
        .create(&create_req(&repo, wt.clone(), "feature"))
        .unwrap();
    std::fs::remove_dir_all(&wt).unwrap();
    let s = f.ops.status(&wt).unwrap();
    assert!(!s.exists && !s.dirty);
    assert_eq!(s.changed_files, 0);
    assert_eq!(s.branch, None);

    let plain = f.path("plain");
    std::fs::create_dir_all(&plain).unwrap();
    assert!(matches!(
        f.ops.status(&plain),
        Err(WorktreeError::NotARepository)
    ));
}

// ----- remove -----

#[test]
fn remove_a_clean_worktree_without_force_keeps_the_branch() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let wt = f.path("wt");
    f.ops
        .create(&create_req(&repo, wt.clone(), "feature"))
        .unwrap();
    f.ops.remove(&repo, &wt, false).unwrap();
    assert!(!wt.exists());
    assert_eq!(f.ops.list(&repo).unwrap().len(), 1);
    assert!(
        f.branches(&repo).contains(&"feature".to_owned()),
        "the branch is never deleted"
    );
}

#[test]
fn remove_a_dirty_worktree_needs_force_and_changes_nothing_without_it() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    for (case, dirty) in [("modified", "README"), ("untracked", "new.txt")] {
        let wt = f.path(&format!("wt-{case}"));
        f.ops.create(&create_req(&repo, wt.clone(), case)).unwrap();
        std::fs::write(wt.join(dirty), "work in progress").unwrap();
        match f.ops.remove(&repo, &wt, false) {
            Err(WorktreeError::Git {
                exit_code: Some(128),
                stderr_first_line,
            }) => {
                assert!(!stderr_first_line.is_empty(), "{case}");
            }
            other => panic!("{case}: {other:?}"),
        }
        assert_eq!(
            std::fs::read_to_string(wt.join(dirty)).unwrap(),
            "work in progress",
            "{case}: nothing was deleted"
        );
        f.ops.remove(&repo, &wt, true).unwrap();
        assert!(!wt.exists(), "{case}");
        assert!(
            f.branches(&repo).contains(&case.to_owned()),
            "{case}: branch kept"
        );
    }
}

#[test]
fn remove_clears_a_registration_whose_folder_is_missing() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let wt = f.path("wt");
    f.ops
        .create(&create_req(&repo, wt.clone(), "feature"))
        .unwrap();
    std::fs::remove_dir_all(&wt).unwrap();
    f.ops.remove(&repo, &wt, false).unwrap();
    assert_eq!(f.ops.list(&repo).unwrap().len(), 1);
    assert!(f.branches(&repo).contains(&"feature".to_owned()));
}

#[test]
fn remove_a_locked_worktree_is_a_git_error_even_with_one_force() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let wt = f.path("wt");
    f.ops
        .create(&create_req(&repo, wt.clone(), "feature"))
        .unwrap();
    f.git(&repo, &["worktree", "lock", wt.to_str().unwrap()]);
    assert!(matches!(
        f.ops.remove(&repo, &wt, false),
        Err(WorktreeError::Git { .. })
    ));
    // `--force` once is not enough for a locked worktree: git wants it twice.
    assert!(matches!(
        f.ops.remove(&repo, &wt, true),
        Err(WorktreeError::Git { .. })
    ));
    assert!(wt.join("README").is_file(), "still there");
    assert_eq!(f.ops.list(&repo).unwrap().len(), 2);
}

#[test]
fn remove_outside_a_repository_and_for_an_unknown_path() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    let plain = f.path("plain");
    std::fs::create_dir_all(&plain).unwrap();
    assert!(matches!(
        f.ops.remove(&plain, &f.path("x"), false),
        Err(WorktreeError::NotARepository)
    ));
    // A folder git does not list is not removed, and not deleted.
    let stranger = f.path("stranger");
    std::fs::create_dir_all(&stranger).unwrap();
    std::fs::write(stranger.join("keep"), "x").unwrap();
    assert!(matches!(
        f.ops.remove(&repo, &stranger, true),
        Err(WorktreeError::Git { .. })
    ));
    assert!(stranger.join("keep").exists());
}

#[test]
fn the_main_checkout_cannot_be_removed() {
    let f = Fixture::new();
    let repo = f.repo("repo");
    assert!(matches!(
        f.ops.remove(&repo, &repo, true),
        Err(WorktreeError::Git { .. })
    ));
    assert!(repo.join("README").exists());
}
