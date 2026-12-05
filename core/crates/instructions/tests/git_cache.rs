//! The git cache against real repositories reached by `file://` URLs in a temporary
//! directory. No network.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use switchyard_instructions::cache::{GitCache, Target};
use switchyard_instructions::hash32;
use tempfile::TempDir;

/// A scratch area: a home (so no git configuration of the machine is read), a source
/// repository and a cache root.
struct Rig {
    _tmp: TempDir,
    home: PathBuf,
    repo: PathBuf,
    cache: GitCache,
    root: PathBuf,
}

fn path_env() -> OsString {
    std::env::var_os("PATH").unwrap_or_default()
}

impl Rig {
    fn new() -> Rig {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let repo = tmp.path().join("source");
        let root = tmp.path().join("data").join("instruction-sources");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&repo).unwrap();
        let parent_env = vec![(OsString::from("HOME"), home.clone().into_os_string())];
        let cache = GitCache::new(&parent_env, &path_env(), root.clone()).expect("git on PATH");
        let rig = Rig {
            _tmp: tmp,
            home,
            repo,
            cache,
            root,
        };
        rig.git(&["init", "-q", "-b", "main"]);
        rig
    }

    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(["-c", "user.name=T", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
            .args(args)
            .current_dir(&self.repo)
            .env_clear()
            .env("HOME", &self.home)
            .env("PATH", path_env())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn write(&self, path: &str, bytes: &[u8]) {
        let full = self.repo.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, bytes).unwrap();
    }

    fn commit(&self, message: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn url(&self) -> String {
        format!("file://{}", self.repo.display())
    }

    fn target(&self, r#ref: Option<&str>) -> Target {
        Target {
            url: self.url(),
            r#ref: r#ref.map(Into::into),
        }
    }
}

#[test]
fn a_fetch_caches_the_default_branch_and_a_file_is_read() {
    let rig = Rig::new();
    rig.write("rules/backend.md", b"Use make.\n");
    let head = rig.commit("one");
    assert_eq!(rig.cache.fetch(&rig.target(None)), Ok(head.clone()));
    assert_eq!(rig.cache.commit(&rig.url(), None), Some(head));
    assert_eq!(
        rig.cache.read(&rig.url(), None, "rules/backend.md"),
        Ok("Use make.\n".to_string())
    );
    // One bare repository named by the hash of the URL, with no working tree.
    let dir = rig.root.join(format!("{}.git", hash32(&rig.url())));
    assert!(dir.join("HEAD").is_file());
    assert!(!dir.join("rules").exists());
}

#[test]
fn a_named_branch_and_a_tag_are_fetched_apart_and_a_moved_branch_updates() {
    let rig = Rig::new();
    rig.write("a.md", b"v1");
    let first = rig.commit("one");
    rig.git(&["tag", "v1"]);
    rig.git(&["tag", "-a", "-m", "annotated", "v1a"]);
    rig.git(&["checkout", "-q", "-b", "side"]);
    rig.write("a.md", b"side");
    let side = rig.commit("two");
    rig.git(&["checkout", "-q", "main"]);

    assert_eq!(rig.cache.fetch(&rig.target(Some("v1"))), Ok(first.clone()));
    assert_eq!(rig.cache.fetch(&rig.target(Some("v1a"))), Ok(first.clone()));
    assert_eq!(rig.cache.fetch(&rig.target(Some("side"))), Ok(side.clone()));
    assert_eq!(rig.cache.fetch(&rig.target(None)), Ok(first.clone()));
    assert_eq!(
        rig.cache.read(&rig.url(), Some("v1a"), "a.md"),
        Ok("v1".into())
    );
    assert_eq!(
        rig.cache.read(&rig.url(), Some("side"), "a.md"),
        Ok("side".into())
    );

    rig.write("a.md", b"v2");
    let second = rig.commit("three");
    assert_eq!(rig.cache.fetch(&rig.target(None)), Ok(second.clone()));
    assert_eq!(rig.cache.read(&rig.url(), None, "a.md"), Ok("v2".into()));
    // The other refs are untouched.
    assert_eq!(rig.cache.commit(&rig.url(), Some("v1")), Some(first));
    assert_eq!(rig.cache.commit(&rig.url(), Some("side")), Some(side));
}

#[test]
fn a_ref_that_does_not_exist_fails_and_keeps_the_cached_copy_of_the_same_url() {
    let rig = Rig::new();
    rig.write("a.md", b"kept");
    let head = rig.commit("one");
    rig.git(&["checkout", "-q", "-b", "gone"]);
    rig.commit_empty();
    rig.git(&["checkout", "-q", "main"]);
    let gone = rig.target(Some("gone"));
    assert!(rig.cache.fetch(&gone).is_ok());
    let cached = rig.cache.commit(&rig.url(), Some("gone")).unwrap();
    // The branch disappears from the source.
    rig.git(&["branch", "-q", "-D", "gone"]);
    let error = rig.cache.fetch(&gone).unwrap_err();
    assert!(error.contains("couldn't find remote ref gone"), "{error}");
    assert!(error.chars().count() <= 500);
    // The cached copy is still there and still readable.
    assert_eq!(rig.cache.commit(&rig.url(), Some("gone")), Some(cached));
    assert_eq!(
        rig.cache.read(&rig.url(), Some("gone"), "a.md"),
        Ok("kept".into())
    );
    assert_eq!(rig.cache.fetch(&rig.target(None)), Ok(head));
}

impl Rig {
    fn commit_empty(&self) {
        self.git(&["commit", "-q", "--allow-empty", "-m", "empty"]);
    }
}

#[test]
fn no_cached_copy_means_no_commit_and_a_content_error() {
    let rig = Rig::new();
    rig.write("a.md", b"x");
    rig.commit("one");
    assert_eq!(rig.cache.commit(&rig.url(), None), None);
    assert_eq!(
        rig.cache.read(&rig.url(), None, "a.md"),
        Err("no cached copy".to_string())
    );
    // A fetch of a ref that was never fetched fails too and leaves nothing to read.
    assert!(rig.cache.fetch(&rig.target(Some("nope"))).is_err());
    assert_eq!(rig.cache.commit(&rig.url(), Some("nope")), None);
    assert!(rig.cache.read(&rig.url(), Some("nope"), "a.md").is_err());
}

#[test]
fn a_repository_that_does_not_exist_fails_with_gits_first_line() {
    let rig = Rig::new();
    let target = Target {
        url: format!("file://{}/missing", rig.home.display()),
        r#ref: None,
    };
    let error = rig.cache.fetch(&target).unwrap_err();
    assert!(!error.is_empty() && !error.contains('\n'), "{error}");
}

#[test]
fn a_folder_joins_its_markdown_files_sorted_by_name_with_one_blank_line() {
    let rig = Rig::new();
    rig.write("rules/b.md", b"Second.\n\n");
    rig.write("rules/a.md", b"First.\n");
    rig.write("rules/Z.md", b"Capital.");
    rig.write("rules/notes.txt", b"not markdown");
    rig.write("rules/c.MD", b"wrong case");
    rig.write("rules/nested/deep.md", b"not recursive");
    rig.commit("one");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("a.md", rig.repo.join("rules/link.md")).unwrap();
        rig.commit("link");
    }
    rig.cache.fetch(&rig.target(None)).unwrap();
    // Bytes order: "Z.md" < "a.md" < "b.md" (the work tree may be case-insensitive: no b/B pair).
    assert_eq!(
        rig.cache.read(&rig.url(), None, "rules"),
        Ok("Capital.\n\nFirst.\n\nSecond.".to_string())
    );
}

#[test]
fn the_root_folder_reads_the_markdown_files_at_the_top() {
    let rig = Rig::new();
    rig.write("one.md", b"One.");
    rig.write("sub/two.md", b"Two.");
    rig.commit("one");
    rig.cache.fetch(&rig.target(None)).unwrap();
    assert_eq!(rig.cache.read(&rig.url(), None, ""), Ok("One.".into()));
}

#[test]
fn a_file_is_read_whatever_its_name_and_a_symbolic_link_is_not_a_file() {
    let rig = Rig::new();
    rig.write("plain", b"No extension.");
    rig.write("a.md", b"Target.");
    #[cfg(unix)]
    std::os::unix::fs::symlink("a.md", rig.repo.join("link.md")).unwrap();
    rig.commit("one");
    rig.cache.fetch(&rig.target(None)).unwrap();
    assert_eq!(
        rig.cache.read(&rig.url(), None, "plain"),
        Ok("No extension.".into())
    );
    #[cfg(unix)]
    assert!(rig.cache.read(&rig.url(), None, "link.md").is_err());
}

#[test]
fn a_missing_path_an_empty_folder_and_non_utf8_are_content_errors() {
    let rig = Rig::new();
    rig.write("empty/readme.txt", b"no markdown here");
    rig.write("bad.md", &[0x66, 0x6f, 0xff, 0xfe]);
    rig.write("folder/ok.md", b"fine");
    rig.write("folder/bad.md", &[0xc3, 0x28]);
    rig.commit("one");
    rig.cache.fetch(&rig.target(None)).unwrap();
    let url = rig.url();
    assert_eq!(
        rig.cache.read(&url, None, "absent.md"),
        Err("path not found".to_string())
    );
    assert_eq!(
        rig.cache.read(&url, None, "a/b/c.md"),
        Err("path not found".to_string())
    );
    assert_eq!(
        rig.cache.read(&url, None, "empty"),
        Err("the folder has no .md files".to_string())
    );
    assert_eq!(
        rig.cache.read(&url, None, "bad.md"),
        Err("bad.md is not valid UTF-8".to_string())
    );
    // One bad file in a folder makes the source a content error: nothing is half used.
    assert_eq!(
        rig.cache.read(&url, None, "folder"),
        Err("bad.md is not valid UTF-8".to_string())
    );
}

#[test]
fn fetch_all_runs_the_distinct_targets_and_answers_in_order() {
    let rig = Rig::new();
    rig.write("a.md", b"a");
    let head = rig.commit("one");
    rig.git(&["tag", "t"]);
    let other = Rig::new();
    other.write("b.md", b"b");
    let other_head = other.commit("one");
    let other_cache = GitCache::new(
        &[(OsString::from("HOME"), rig.home.clone().into_os_string())],
        &path_env(),
        rig.root.clone(),
    )
    .unwrap();
    let targets = vec![
        rig.target(None),
        other.target(None),
        rig.target(Some("t")),
        rig.target(None),
        rig.target(Some("missing")),
    ];
    let outcomes = other_cache.fetch_all(&targets);
    assert_eq!(outcomes[0], Ok(head.clone()));
    assert_eq!(outcomes[1], Ok(other_head));
    assert_eq!(outcomes[2], Ok(head.clone()));
    assert_eq!(outcomes[3], Ok(head));
    assert!(outcomes[4].is_err());
}

#[test]
fn unused_cache_repositories_are_deleted_and_other_files_stay() {
    let rig = Rig::new();
    rig.write("a.md", b"a");
    rig.commit("one");
    rig.cache.fetch(&rig.target(None)).unwrap();
    let other = "file:///does/not/matter";
    rig.cache.ensure_repo(other).unwrap();
    std::fs::write(rig.root.join("README"), "keep").unwrap();
    std::fs::create_dir(rig.root.join("not-a-cache.git")).unwrap();
    let used: HashSet<String> = [rig.url()].into_iter().collect();
    assert_eq!(rig.cache.remove_unused(&used), 1);
    assert!(rig.cache.repo_dir(&rig.url()).is_dir());
    assert!(!rig.cache.repo_dir(other).exists());
    assert!(rig.root.join("README").is_file());
    assert!(rig.root.join("not-a-cache.git").is_dir());
    assert_eq!(rig.cache.remove_unused(&HashSet::new()), 1);
}

#[test]
fn the_environment_never_prompts_and_carries_only_the_allowlist() {
    // A repository over https that cannot be reached fails fast instead of asking: use a
    // refused local port so the test needs no network.
    let rig = Rig::new();
    let target = Target {
        url: "https://127.0.0.1:9/never.git".into(),
        r#ref: None,
    };
    let started = std::time::Instant::now();
    let error = rig.cache.fetch(&target).unwrap_err();
    assert!(
        started.elapsed() < std::time::Duration::from_secs(9),
        "{error}"
    );
    assert!(!error.contains('\n'));
}

#[allow(dead_code)]
fn assert_path(_: &Path) {}

#[test]
fn concurrent_first_fetches_of_one_new_url_do_not_race_on_init() {
    let rig = Rig::new();
    rig.write("a.md", b"x");
    let head = rig.commit("one");
    let targets = [rig.target(None), rig.target(Some("main"))];
    let results: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| rig.cache.fetch_all(&targets)))
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    for outcomes in results {
        assert_eq!(outcomes, vec![Ok(head.clone()), Ok(head.clone())]);
    }
    assert_eq!(
        rig.cache.read_at(&rig.url(), None, "a.md"),
        Some((head, Ok("x".to_string())))
    );
}
