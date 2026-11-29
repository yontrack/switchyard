//! `GitWorktreeOps`: the git commands of `adapter.md` section 8, one per table row.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use switchyard_platform::paths::canonical_for_compare;
use switchyard_platform::process::run_capture;
use switchyard_platform::{PlatformError, env};

use crate::parse::{count_status_entries, first_line, one_line, parse_worktree_list};
use crate::{
    CreateWorktree, CreatedWorktree, GitStatus, GitWorktree, RepoInfo, WorktreeError, WorktreeOps,
};

/// A worktree add or remove on a large repository can take a while; nothing here is
/// interactive, so the limit only catches a hung git.
const GIT_TIMEOUT: Duration = Duration::from_secs(120);

/// Runs `git` with the child environment of the platform module. Cheap to clone.
#[derive(Debug, Clone)]
pub struct GitWorktreeOps {
    program: PathBuf,
    env: Vec<(OsString, OsString)>,
}

struct GitOut {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    code: Option<i32>,
}

impl GitOut {
    fn ok(&self) -> bool {
        self.code == Some(0)
    }

    fn error(&self) -> WorktreeError {
        WorktreeError::Git {
            exit_code: self.code,
            stderr_first_line: first_line(&self.stderr),
        }
    }
}

fn git_missing() -> WorktreeError {
    WorktreeError::Git {
        exit_code: None,
        stderr_first_line: "git was not found".to_owned(),
    }
}

impl GitWorktreeOps {
    /// Resolve `git` on `path_env` (the login PATH, or the test override) and build its
    /// environment with `platform::env::child_env(parent_env, path_env)`
    /// (`AppCoreConfig.parent_env`), so in tests `HOME` is the test home and the owner's git
    /// configuration is not read.
    pub fn new(
        parent_env: &[(OsString, OsString)],
        path_env: &OsStr,
    ) -> Result<Self, WorktreeError> {
        let program = env::resolve_program("git", path_env).ok_or_else(git_missing)?;
        Ok(Self::with_program(
            program,
            env::child_env(parent_env, path_env),
        ))
    }

    /// `program` is run with exactly `env` plus the variables git needs to be predictable:
    /// `GIT_TERMINAL_PROMPT=0` (never ask for credentials), `GIT_OPTIONAL_LOCKS=0` (a status
    /// read does not rewrite the index) and `LC_ALL=C` (stable messages for the stderr line).
    /// Any `LANG`, `LANGUAGE` or `LC_*` in `env` is replaced.
    pub fn with_program(program: PathBuf, env: Vec<(OsString, OsString)>) -> Self {
        let ours = [
            "GIT_TERMINAL_PROMPT",
            "GIT_OPTIONAL_LOCKS",
            "LANGUAGE",
            "LANG",
        ];
        let mut env: Vec<(OsString, OsString)> = env
            .into_iter()
            .filter(|(k, _)| {
                let k = k.to_string_lossy();
                !ours.iter().any(|o| k.eq_ignore_ascii_case(o)) && !k.starts_with("LC_")
            })
            .collect();
        env.push(("GIT_TERMINAL_PROMPT".into(), "0".into()));
        env.push(("GIT_OPTIONAL_LOCKS".into(), "0".into()));
        env.push(("LC_ALL".into(), "C".into()));
        Self { program, env }
    }

    /// `git <args>`; the exit code is the caller's to judge.
    fn run(&self, args: &[OsString]) -> Result<GitOut, WorktreeError> {
        match run_capture(&self.program, args, &self.env, None, GIT_TIMEOUT) {
            Ok(out) => Ok(GitOut {
                stdout: out.stdout,
                stderr: out.stderr,
                code: out.exit.code,
            }),
            Err(PlatformError::Io(e)) => Err(WorktreeError::Io(e)),
            Err(PlatformError::ProgramNotFound) => Err(git_missing()),
            Err(PlatformError::Timeout(_)) => Err(WorktreeError::Git {
                exit_code: None,
                stderr_first_line: "git timed out".to_owned(),
            }),
            Err(e) => Err(WorktreeError::Git {
                exit_code: None,
                stderr_first_line: e.to_string(),
            }),
        }
    }

    /// `git -C <dir> <args>`.
    fn run_in(&self, dir: &Path, args: &[&str]) -> Result<GitOut, WorktreeError> {
        let mut full: Vec<OsString> = vec!["-C".into(), dir.as_os_str().to_owned()];
        full.extend(args.iter().map(OsString::from));
        self.run(&full)
    }

    /// `git -C <dir> <args>` that must exit 0.
    fn run_in_ok(&self, dir: &Path, args: &[&str]) -> Result<GitOut, WorktreeError> {
        let out = self.run_in(dir, args)?;
        if out.ok() { Ok(out) } else { Err(out.error()) }
    }

    /// `NotARepository` unless `root` is inside a git repository.
    fn ensure_repo(&self, root: &Path) -> Result<(), WorktreeError> {
        if !root.is_dir() {
            return Err(WorktreeError::NotARepository);
        }
        let out = self.run_in(root, &["rev-parse", "--git-dir"])?;
        if out.ok() {
            Ok(())
        } else {
            Err(WorktreeError::NotARepository)
        }
    }

    /// The branch HEAD names, `None` on a detached HEAD or a repository with no commit.
    fn current_branch(&self, dir: &Path) -> Result<Option<String>, WorktreeError> {
        let out = self.run_in(dir, &["rev-parse", "--abbrev-ref", "HEAD"])?;
        if !out.ok() {
            return Ok(None);
        }
        let name = one_line(&out.stdout);
        Ok((!name.is_empty() && name != "HEAD").then_some(name))
    }
}

/// A name that git could read as an option, or as an alias of HEAD (`@`) or of an earlier
/// branch (`@{-1}`), instead of a branch. `check-ref-format --branch` accepts `@`.
fn branch_name_is_unsafe(branch: &str) -> bool {
    branch.is_empty() || branch.starts_with('-') || branch == "@" || branch.starts_with("@{")
}

/// `<path>` must not exist, or be an empty directory (git accepts both); anything else,
/// symbolic links included, is `PathTaken`.
pub(crate) fn path_is_free(path: &Path) -> Result<bool, WorktreeError> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.into()),
        Ok(md) if md.is_dir() => Ok(std::fs::read_dir(path)?.next().is_none()),
        Ok(_) => Ok(false),
    }
}

impl WorktreeOps for GitWorktreeOps {
    fn inspect(&self, path: &Path) -> Result<RepoInfo, WorktreeError> {
        let outside = RepoInfo {
            git_root: None,
            main_root: None,
            current_branch: None,
            is_worktree: false,
        };
        if !path.is_dir() {
            return Ok(outside);
        }
        let top = self.run_in(path, &["rev-parse", "--show-toplevel"])?;
        if !top.ok() {
            // Exit 128: not a repository, a bare one (no work tree), or git refuses the
            // directory (safe.directory). In each case there is no checkout to report.
            return Ok(outside);
        }
        let git_root = PathBuf::from(one_line(&top.stdout));
        let current_branch = self.current_branch(path)?;
        let common = self.run_in_ok(
            path,
            &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        )?;
        let git_dir =
            self.run_in_ok(path, &["rev-parse", "--path-format=absolute", "--git-dir"])?;
        let common = PathBuf::from(one_line(&common.stdout));
        let git_dir = PathBuf::from(one_line(&git_dir.stdout));
        let same = |a: &Path, b: &Path| match (canonical_for_compare(a), canonical_for_compare(b)) {
            (Ok(a), Ok(b)) => a == b,
            _ => a == b,
        };
        let is_worktree = !same(&common, &git_dir);
        // Design choice: "main_root = parent of the common dir" holds for the usual layout
        // (`<root>/.git`). A repository with a differently named git directory (a submodule's
        // `.git/modules/x`, a separate git dir, a bare repository's worktree) has no such
        // parent: its checkout root is the answer when this is not a linked worktree, and
        // there is none for a linked worktree of such a repository.
        let main_root = if common.file_name().is_some_and(|n| n == ".git") {
            common.parent().map(Path::to_path_buf)
        } else if is_worktree {
            None
        } else {
            Some(git_root.clone())
        };
        Ok(RepoInfo {
            git_root: Some(git_root),
            main_root,
            current_branch,
            is_worktree,
        })
    }

    fn create(&self, req: &CreateWorktree) -> Result<CreatedWorktree, WorktreeError> {
        self.ensure_repo(&req.repo_root)?;
        if branch_name_is_unsafe(&req.branch) {
            return Err(WorktreeError::InvalidBranchName);
        }
        if req
            .base_ref
            .as_deref()
            .is_some_and(|b| b.is_empty() || b.starts_with('-'))
        {
            return Err(WorktreeError::Git {
                exit_code: None,
                stderr_first_line: "invalid base ref".to_owned(),
            });
        }
        if req.existing_branch {
            // Never lets git guess a branch from a remote or create one.
            if !self.branch_exists(&req.repo_root, &req.branch)? {
                return Err(WorktreeError::BranchNotFound);
            }
        } else {
            let check = self.run_in(
                &req.repo_root,
                &["check-ref-format", "--branch", &req.branch],
            )?;
            // `--branch` expands `@` and `@{-1}` into a branch name and prints it; a name
            // that prints as something else is not the name of a new branch.
            if !check.ok() || one_line(&check.stdout) != req.branch {
                return Err(WorktreeError::InvalidBranchName);
            }
            if self.branch_exists(&req.repo_root, &req.branch)? {
                return Err(WorktreeError::BranchExists);
            }
        }
        if !path_is_free(&req.path)? {
            return Err(WorktreeError::PathTaken);
        }

        // No `-f`, ever: git itself refuses a branch checked out elsewhere and a non-empty
        // folder.
        let mut args: Vec<OsString> = vec![
            "-C".into(),
            req.repo_root.as_os_str().to_owned(),
            "worktree".into(),
            "add".into(),
        ];
        if req.existing_branch {
            args.push(req.path.as_os_str().to_owned());
            args.push(req.branch.clone().into());
        } else {
            args.push("-b".into());
            args.push(req.branch.clone().into());
            args.push(req.path.as_os_str().to_owned());
            args.push(
                req.base_ref
                    .clone()
                    .unwrap_or_else(|| "HEAD".to_owned())
                    .into(),
            );
        }
        let out = self.run(&args)?;
        if !out.ok() {
            return Err(out.error());
        }
        let head = self.run_in_ok(&req.path, &["rev-parse", "HEAD"])?;
        Ok(CreatedWorktree {
            path: req.path.clone(),
            branch: req.branch.clone(),
            base_commit: one_line(&head.stdout),
        })
    }

    fn list(&self, repo_root: &Path) -> Result<Vec<GitWorktree>, WorktreeError> {
        self.ensure_repo(repo_root)?;
        let out = self.run_in_ok(repo_root, &["worktree", "list", "--porcelain", "-z"])?;
        Ok(parse_worktree_list(&out.stdout))
    }

    fn branch_exists(&self, repo_root: &Path, branch: &str) -> Result<bool, WorktreeError> {
        self.ensure_repo(repo_root)?;
        let full = format!("refs/heads/{branch}");
        let out = self.run_in(repo_root, &["rev-parse", "--verify", "--quiet", &full])?;
        match out.code {
            Some(0) => Ok(true),
            Some(1) => Ok(false),
            _ => Err(out.error()),
        }
    }

    fn status(&self, worktree_path: &Path) -> Result<GitStatus, WorktreeError> {
        if !worktree_path.is_dir() {
            return Ok(GitStatus {
                exists: false,
                dirty: false,
                changed_files: 0,
                branch: None,
            });
        }
        self.ensure_repo(worktree_path)?;
        let out = self.run_in_ok(
            worktree_path,
            &["status", "--porcelain=v1", "-z", "--untracked-files=normal"],
        )?;
        let changed_files = count_status_entries(&out.stdout);
        Ok(GitStatus {
            exists: true,
            dirty: changed_files > 0,
            changed_files,
            branch: self.current_branch(worktree_path)?,
        })
    }

    fn remove(
        &self,
        repo_root: &Path,
        worktree_path: &Path,
        force: bool,
    ) -> Result<(), WorktreeError> {
        self.ensure_repo(repo_root)?;
        let mut args: Vec<OsString> = vec![
            "-C".into(),
            repo_root.as_os_str().to_owned(),
            "worktree".into(),
            "remove".into(),
        ];
        if force {
            args.push("--force".into());
        }
        args.push(worktree_path.as_os_str().to_owned());
        let out = self.run(&args)?;
        if out.ok() { Ok(()) } else { Err(out.error()) }
    }
}
