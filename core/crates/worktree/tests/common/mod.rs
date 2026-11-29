//! Throwaway git repositories for the worktree tests: a temporary directory per test, global
//! and system git configuration disabled, a fixed identity and dates, no network.

#![allow(dead_code)]

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use switchyard_platform::env::resolve_program;
use switchyard_platform::paths::canonical_for_compare;
use switchyard_platform::process::run_capture;
use switchyard_worktree::GitWorktreeOps;
use tempfile::TempDir;

pub struct Fixture {
    /// Holds everything; removed on drop.
    pub tmp: TempDir,
    pub ops: GitWorktreeOps,
    git: PathBuf,
    env: Vec<(OsString, OsString)>,
}

fn kv(k: &str, v: impl AsRef<OsStr>) -> (OsString, OsString) {
    (OsString::from(k), v.as_ref().to_owned())
}

impl Fixture {
    pub fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let path = std::env::var_os("PATH").unwrap_or_default();
        let git = resolve_program("git", &path).expect("git is installed");
        let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
        let mut env = vec![
            kv("PATH", &path),
            kv("HOME", &home),
            kv("USERPROFILE", &home),
            kv("XDG_CONFIG_HOME", home.join(".config")),
            kv("GIT_CONFIG_GLOBAL", null),
            kv("GIT_CONFIG_NOSYSTEM", "1"),
            kv("GIT_AUTHOR_NAME", "Test Author"),
            kv("GIT_AUTHOR_EMAIL", "author@example.invalid"),
            kv("GIT_COMMITTER_NAME", "Test Committer"),
            kv("GIT_COMMITTER_EMAIL", "committer@example.invalid"),
            kv("GIT_AUTHOR_DATE", "2020-01-01T00:00:00+0000"),
            kv("GIT_COMMITTER_DATE", "2020-01-01T00:00:00+0000"),
        ];
        // Windows needs these for git to start at all.
        for key in ["SystemRoot", "TEMP", "TMP", "COMSPEC", "PATHEXT"] {
            if let Some(v) = std::env::var_os(key) {
                env.push(kv(key, v));
            }
        }
        let ops = GitWorktreeOps::with_program(git.clone(), env.clone());
        Fixture { tmp, ops, git, env }
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.tmp.path().join(rel)
    }

    /// Run git in `dir` with the same environment as the ops; panics unless it exits 0.
    pub fn git(&self, dir: &Path, args: &[&str]) -> String {
        let (code, out, err) = self.git_any(dir, args);
        assert_eq!(code, Some(0), "git {args:?} failed: {err}");
        out
    }

    /// `(exit code, stdout, stderr)`.
    pub fn git_any(&self, dir: &Path, args: &[&str]) -> (Option<i32>, String, String) {
        let mut full: Vec<OsString> = vec!["-C".into(), dir.into()];
        full.extend(args.iter().map(OsString::from));
        let out = run_capture(&self.git, &full, &self.env, None, Duration::from_secs(60)).unwrap();
        (
            out.exit.code,
            String::from_utf8_lossy(&out.stdout).trim_end().to_owned(),
            String::from_utf8_lossy(&out.stderr).trim_end().to_owned(),
        )
    }

    /// A repository with one commit on `main` (file `README` holding "hello").
    pub fn repo(&self, name: &str) -> PathBuf {
        let dir = self.path(name);
        std::fs::create_dir_all(&dir).unwrap();
        self.git(&dir, &["init", "-q", "-b", "main"]);
        std::fs::write(dir.join("README"), "hello\n").unwrap();
        self.git(&dir, &["add", "README"]);
        self.git(&dir, &["commit", "-q", "-m", "first"]);
        // git's own spelling of the root (symbolic links resolved), as `inspect` reports it.
        PathBuf::from(self.git(&dir, &["rev-parse", "--show-toplevel"]))
    }

    pub fn commit_file(&self, repo: &Path, name: &str, contents: &str) {
        std::fs::write(repo.join(name), contents).unwrap();
        self.git(repo, &["add", name]);
        self.git(repo, &["commit", "-q", "-m", name]);
    }

    pub fn head(&self, dir: &Path) -> String {
        self.git(dir, &["rev-parse", "HEAD"])
    }

    pub fn branches(&self, repo: &Path) -> Vec<String> {
        self.git(
            repo,
            &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
        )
        .lines()
        .map(str::to_owned)
        .collect()
    }
}

/// Paths from git and from the test compare equal after resolving links and case.
pub fn same(a: &Path, b: &Path) -> bool {
    canonical_for_compare(a).unwrap() == canonical_for_compare(b).unwrap()
}
