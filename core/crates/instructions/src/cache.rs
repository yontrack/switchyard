//! The git cache of instruction sources (`commands.md` section 4.15, "Fetch").
//!
//! One bare repository per URL under `<root>/<first 32 hex of sha256(url)>.git`. Each ref is
//! fetched shallow into `refs/switchyard/<first 32 hex of sha256(ref or "HEAD")>`; no working
//! tree exists. Files are read with `git ls-tree` and `git cat-file`.
//!
//! Git runs through `switchyard_platform::process::run_capture`: the child allowlist plus
//! `SSH_AUTH_SOCK`, `GIT_TERMINAL_PROMPT=0`, no `GIT_ASKPASS`, `LC_ALL=C`, stdin closed, 10 s
//! per fetch. Authentication is whatever the user's git already has; nothing here reads,
//! stores or passes a credential. Nothing here logs, and no content or URL is put in an
//! error other than git's own first stderr line with any `user:secret@` removed.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use switchyard_platform::process::run_capture;
use switchyard_platform::{PlatformError, env};

use crate::{hash32, sanitize};

/// A fetch is killed after this long.
pub const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
/// Reads and `init` are local: a generous bound that only catches a hung git.
const LOCAL_TIMEOUT: Duration = Duration::from_secs(30);
/// What a timed out fetch records.
pub const TIMED_OUT: &str = "timed out after 10 s";

/// One thing to fetch: a URL and a ref (`None`: the remote's HEAD).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Target {
    pub url: String,
    pub r#ref: Option<String>,
}

/// The outcome of one fetch: the commit now cached, or git's error line.
pub type FetchOutcome = Result<String, String>;

/// The cache of every source URL. Cheap to clone.
#[derive(Debug, Clone)]
pub struct GitCache {
    program: PathBuf,
    env: Vec<(OsString, OsString)>,
    root: PathBuf,
    /// One lock per URL: two fetches into one repository collide on git's own lock files
    /// (`shallow.lock`), so they take turns. Shared by every clone.
    locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
}

/// Exit code, standard output and standard error of one git run.
type GitOutput = (Option<i32>, Vec<u8>, Vec<u8>);

/// What `GitCache::read` found.
pub type ReadOutcome = Result<String, String>;

impl GitCache {
    /// `git` resolved on `path_env`, the environment built from `parent_env`'s allowlist.
    /// `Err` carries the message a fetch would record.
    pub fn new(
        parent_env: &[(OsString, OsString)],
        path_env: &OsStr,
        root: PathBuf,
    ) -> Result<Self, String> {
        let program = env::resolve_program("git", path_env).ok_or("git was not found")?;
        let mut env = env::child_env(parent_env, path_env);
        // `SSH_AUTH_SOCK` is the one variable beyond the allowlist: git over ssh needs the
        // user's agent (`commands.md` section 4.15).
        if let Some(sock) = parent_env.iter().find(|(k, _)| k == "SSH_AUTH_SOCK") {
            env.push(sock.clone());
        }
        Ok(Self::with_program(program, env, root))
    }

    /// `program` run with exactly `env` plus the variables of the contract. Any `LANG`,
    /// `LANGUAGE`, `LC_*`, `GIT_ASKPASS` or `GIT_TERMINAL_PROMPT` in `env` is replaced.
    pub fn with_program(program: PathBuf, env: Vec<(OsString, OsString)>, root: PathBuf) -> Self {
        let mut env: Vec<(OsString, OsString)> = env
            .into_iter()
            .filter(|(k, _)| {
                let k = k.to_string_lossy();
                !(k == "LANG"
                    || k == "LANGUAGE"
                    || k.starts_with("LC_")
                    || k == "GIT_ASKPASS"
                    || k == "GIT_TERMINAL_PROMPT"
                    || k == "GIT_ALLOW_PROTOCOL")
            })
            .collect();
        env.push(("GIT_TERMINAL_PROMPT".into(), "0".into()));
        env.push(("LC_ALL".into(), "C".into()));
        // The URL forms of the contract, and nothing else, even through a redirect.
        env.push(("GIT_ALLOW_PROTOCOL".into(), "file:https:ssh".into()));
        Self {
            program,
            env,
            root,
            locks: Arc::default(),
        }
    }

    /// `<root>/<first 32 hex of sha256(url)>.git`.
    pub fn repo_dir(&self, url: &str) -> PathBuf {
        self.root.join(format!("{}.git", hash32(url)))
    }

    /// `refs/switchyard/<first 32 hex of sha256(ref or "HEAD")>`.
    pub fn ref_name(r#ref: Option<&str>) -> String {
        format!("refs/switchyard/{}", hash32(r#ref.unwrap_or("HEAD")))
    }

    fn git(
        &self,
        dir: Option<&Path>,
        args: &[&OsStr],
        timeout: Duration,
    ) -> Result<GitOutput, PlatformError> {
        let mut full: Vec<OsString> = Vec::new();
        if let Some(dir) = dir {
            full.push("-C".into());
            full.push(dir.as_os_str().to_owned());
        }
        full.extend(args.iter().map(|a| (*a).to_owned()));
        let out = run_capture(&self.program, &full, &self.env, None, timeout)?;
        Ok((out.exit.code, out.stdout, out.stderr))
    }

    fn git_str(
        &self,
        dir: &Path,
        args: &[&str],
        timeout: Duration,
    ) -> Result<GitOutput, PlatformError> {
        let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        self.git(Some(dir), &args, timeout)
    }

    fn url_lock(&self, url: &str) -> Arc<Mutex<()>> {
        let mut locks = self.locks.lock().unwrap_or_else(|p| p.into_inner());
        Arc::clone(locks.entry(url.to_string()).or_default())
    }

    /// Creates the bare repository of `url` if it does not exist.
    pub fn ensure_repo(&self, url: &str) -> Result<PathBuf, String> {
        let dir = self.repo_dir(url);
        if dir.join("HEAD").is_file() {
            return Ok(dir);
        }
        // Two first fetches of one URL would collide on git's `config.lock`: take the turn.
        let lock = self.url_lock(url);
        let _turn = lock.lock().unwrap_or_else(|p| p.into_inner());
        if dir.join("HEAD").is_file() {
            return Ok(dir);
        }
        std::fs::create_dir_all(&self.root)
            .map_err(|e| format!("cannot create the cache: {}", e.kind()))?;
        let init: [&OsStr; 3] = [OsStr::new("init"), OsStr::new("--bare"), dir.as_os_str()];
        match self.git(None, &init, LOCAL_TIMEOUT) {
            Ok((Some(0), ..)) => Ok(dir),
            Ok((_, _, stderr)) => Err(sanitize::first_line(&stderr)),
            Err(e) => Err(platform_message(&e)),
        }
    }

    /// Fetches `target` into its cache repository: `git fetch --depth 1 --no-tags
    /// --no-recurse-submodules -- <url> +<ref or HEAD>:refs/switchyard/<hash>`. The commit now
    /// cached, or the error line to record. A failure leaves the previous copy in place.
    pub fn fetch(&self, target: &Target) -> FetchOutcome {
        let dir = self.ensure_repo(&target.url)?;
        self.fetch_into(&dir, target)
    }

    fn fetch_into(&self, dir: &Path, target: &Target) -> FetchOutcome {
        let lock = self.url_lock(&target.url);
        let _turn = lock.lock().unwrap_or_else(|p| p.into_inner());
        let refspec = format!(
            "+{}:{}",
            target.r#ref.as_deref().unwrap_or("HEAD"),
            Self::ref_name(target.r#ref.as_deref())
        );
        let args: [&OsStr; 8] = [
            OsStr::new("fetch"),
            OsStr::new("--depth"),
            OsStr::new("1"),
            OsStr::new("--no-tags"),
            OsStr::new("--no-recurse-submodules"),
            OsStr::new("--"),
            OsStr::new(&target.url),
            OsStr::new(&refspec),
        ];
        match self.git(Some(dir), &args, FETCH_TIMEOUT) {
            Ok((Some(0), ..)) => {}
            Ok((_, _, stderr)) => {
                let line = sanitize::first_line(&stderr);
                return Err(if line.is_empty() {
                    "git fetch failed".to_string()
                } else {
                    line
                });
            }
            Err(PlatformError::Timeout(_)) => return Err(TIMED_OUT.to_string()),
            Err(e) => return Err(platform_message(&e)),
        }
        self.commit_in(dir, target.r#ref.as_deref())
            .ok_or_else(|| "the fetched ref has no commit".to_string())
    }

    /// Fetches every distinct target, the fetches in parallel (one thread each, so a launch
    /// waits about one timeout; refs of one URL take turns, see `locks`). The repositories are created first, one per URL. Results
    /// are in the order of `targets`; a duplicate gets the outcome of its first occurrence.
    pub fn fetch_all(&self, targets: &[Target]) -> Vec<FetchOutcome> {
        let mut distinct: Vec<&Target> = Vec::new();
        for target in targets {
            if !distinct.contains(&target) {
                distinct.push(target);
            }
        }
        let mut repos: Vec<(&str, Result<PathBuf, String>)> = Vec::new();
        for target in &distinct {
            if !repos.iter().any(|(url, _)| *url == target.url) {
                repos.push((&target.url, self.ensure_repo(&target.url)));
            }
        }
        let outcomes: Vec<FetchOutcome> = std::thread::scope(|scope| {
            let handles: Vec<_> = distinct
                .iter()
                .map(|target| {
                    let repo = repos
                        .iter()
                        .find(|(url, _)| *url == target.url)
                        .map(|(_, r)| r.clone())
                        .unwrap_or_else(|| Err("no repository".into()));
                    scope.spawn(move || match repo {
                        Ok(dir) => self.fetch_into(&dir, target),
                        Err(e) => Err(e),
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_else(|_| Err("the fetch failed".into())))
                .collect()
        });
        targets
            .iter()
            .map(|t| {
                let i = distinct.iter().position(|d| *d == t).unwrap_or(0);
                outcomes[i].clone()
            })
            .collect()
    }

    /// The full SHA of the cached copy of `(url, ref)`; `None` when there is none.
    pub fn commit(&self, url: &str, r#ref: Option<&str>) -> Option<String> {
        let dir = self.repo_dir(url);
        if !dir.join("HEAD").is_file() {
            return None;
        }
        self.commit_in(&dir, r#ref)
    }

    fn commit_in(&self, dir: &Path, r#ref: Option<&str>) -> Option<String> {
        let spec = format!("{}^{{commit}}", Self::ref_name(r#ref));
        let (code, stdout, _) = self
            .git_str(
                dir,
                &["rev-parse", "--verify", "--quiet", &spec],
                LOCAL_TIMEOUT,
            )
            .ok()?;
        let sha = String::from_utf8(stdout).ok()?.trim().to_string();
        (code == Some(0) && !sha.is_empty()).then_some(sha)
    }

    /// The content at `path` of the cached copy of `(url, ref)`: a file, or every `*.md` file
    /// directly in a folder, sorted by name as bytes and joined by one blank line.
    /// Symbolic links and submodules are skipped. `Err` is a content error: no cached copy, a
    /// missing path, an empty folder, a file that is not UTF-8.
    pub fn read(&self, url: &str, r#ref: Option<&str>, path: &str) -> ReadOutcome {
        match self.read_at(url, r#ref, path) {
            Some((_, content)) => content,
            None => Err("no cached copy".to_string()),
        }
    }

    /// Resolves the commit of `(url, ref)` once and reads `path` from that commit, so the
    /// commit returned is the one the content comes from. `None`: no cached copy.
    pub fn read_at(
        &self,
        url: &str,
        r#ref: Option<&str>,
        path: &str,
    ) -> Option<(String, ReadOutcome)> {
        let commit = self.commit(url, r#ref)?;
        let content = self.read_commit(&self.repo_dir(url), &commit, path);
        Some((commit, content))
    }

    fn read_commit(&self, dir: &Path, commit: &str, path: &str) -> ReadOutcome {
        let entries = self.list(dir, commit, path)?;
        match entries.as_slice() {
            // The root tree, or a folder: its Markdown files.
            _ if path.is_empty() => self.read_folder(dir, entries),
            [entry] if entry.kind == "blob" && entry.is_file() => self.read_blob(dir, entry),
            [entry] if entry.kind == "tree" => {
                let inner = self.list(dir, &entry.oid, "")?;
                self.read_folder(dir, inner)
            }
            [] => Err("path not found".to_string()),
            _ => Err("path is not a file or a folder".to_string()),
        }
    }

    /// `git ls-tree -z <treeish> [-- <path>]`.
    fn list(&self, dir: &Path, treeish: &str, path: &str) -> Result<Vec<TreeEntry>, String> {
        let mut args: Vec<&str> = vec!["ls-tree", "-z", treeish];
        if !path.is_empty() {
            args.push("--");
            args.push(path);
        }
        let (code, stdout, stderr) = self
            .git_str(dir, &args, LOCAL_TIMEOUT)
            .map_err(|e| platform_message(&e))?;
        if code != Some(0) {
            return Err(sanitize::first_line(&stderr));
        }
        Ok(parse_tree(&stdout))
    }

    fn read_blob(&self, dir: &Path, entry: &TreeEntry) -> ReadOutcome {
        let (code, stdout, stderr) = self
            .git_str(dir, &["cat-file", "blob", &entry.oid], LOCAL_TIMEOUT)
            .map_err(|e| platform_message(&e))?;
        if code != Some(0) {
            return Err(sanitize::first_line(&stderr));
        }
        String::from_utf8(stdout)
            .map_err(|_| format!("{} is not valid UTF-8", entry.name_for_error()))
    }

    fn read_folder(&self, dir: &Path, mut entries: Vec<TreeEntry>) -> ReadOutcome {
        entries.retain(|e| e.kind == "blob" && e.is_file() && e.name.ends_with(b".md"));
        // `git ls-tree` lists in byte order already; sort anyway, the contract names it.
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        if entries.is_empty() {
            return Err("the folder has no .md files".to_string());
        }
        let mut parts = Vec::with_capacity(entries.len());
        for entry in &entries {
            parts.push(self.read_blob(dir, entry)?.trim_end().to_string());
        }
        Ok(parts.join("\n\n"))
    }

    /// Deletes every cache repository whose URL is not in `used`; the URLs of the deleted ones
    /// are not known (only their hashes), so the caller deletes its rows by URL itself.
    /// Returns how many repositories were deleted. Other files in the root are left alone.
    pub fn remove_unused(&self, used: &HashSet<String>) -> usize {
        let keep: HashSet<String> = used.iter().map(|u| format!("{}.git", hash32(u))).collect();
        let Ok(entries) = std::fs::read_dir(&self.root) else {
            return 0;
        };
        let mut removed = 0;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let ours = name.len() == 36
                && name.ends_with(".git")
                && name[..32].bytes().all(|b| b.is_ascii_hexdigit());
            if ours
                && !keep.contains(&name)
                && entry.file_type().is_ok_and(|t| t.is_dir())
                && std::fs::remove_dir_all(entry.path()).is_ok()
            {
                removed += 1;
            }
        }
        removed
    }
}

fn platform_message(error: &PlatformError) -> String {
    match error {
        PlatformError::Timeout(_) => TIMED_OUT.to_string(),
        PlatformError::ProgramNotFound => "git was not found".to_string(),
        PlatformError::Io(e) => sanitize::cap(&format!("git could not run: {}", e.kind())),
        other => sanitize::cap(&other.to_string()),
    }
}

/// One line of `git ls-tree -z`: `<mode> SP <type> SP <oid> TAB <name> NUL`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TreeEntry {
    mode: String,
    kind: String,
    oid: String,
    name: Vec<u8>,
}

impl TreeEntry {
    /// A regular file (not a symbolic link `120000`, not a submodule).
    fn is_file(&self) -> bool {
        self.mode == "100644" || self.mode == "100755"
    }

    fn name_for_error(&self) -> String {
        String::from_utf8_lossy(&self.name).into_owned()
    }
}

fn parse_tree(out: &[u8]) -> Vec<TreeEntry> {
    out.split(|b| *b == 0)
        .filter(|r| !r.is_empty())
        .filter_map(|record| {
            let tab = record.iter().position(|b| *b == b'\t')?;
            let head = std::str::from_utf8(&record[..tab]).ok()?;
            let mut fields = head.split(' ');
            Some(TreeEntry {
                mode: fields.next()?.to_string(),
                kind: fields.next()?.to_string(),
                oid: fields.next()?.to_string(),
                name: record[tab + 1..].to_vec(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ls_tree_output_is_parsed_with_names_as_bytes() {
        let out = b"100644 blob aaa\ta b.md\x00040000 tree bbb\tsub\x00120000 blob ccc\tlink\x00";
        let entries = parse_tree(out);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].name, b"a b.md");
        assert!(entries[0].is_file());
        assert_eq!(entries[1].kind, "tree");
        assert!(!entries[2].is_file());
    }

    #[test]
    fn a_ref_name_is_the_hash_of_the_ref_or_head() {
        assert_eq!(
            GitCache::ref_name(None),
            format!("refs/switchyard/{}", hash32("HEAD"))
        );
        assert_ne!(GitCache::ref_name(Some("main")), GitCache::ref_name(None));
    }
}
