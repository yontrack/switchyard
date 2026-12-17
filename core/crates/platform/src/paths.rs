//! App data, log, runtime and worktree paths, private files, path comparison
//! (`adapter.md` section 9, `paths`).

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{PlatformError, Result};

/// The bundle identifier; the per-user data directory is named after it (`schema.md` section 1).
pub const APP_IDENTIFIER: &str = "io.github.yontrack.switchyard";

/// The app data directory and the paths derived from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDir {
    root: PathBuf,
}

impl DataDir {
    /// The override (`AppCoreConfig.data_dir`, or `SWITCHYARD_DATA_DIR` in the app) if given,
    /// else the per-user directory for [`APP_IDENTIFIER`]:
    ///
    /// - macOS: `~/Library/Application Support/<id>`
    /// - Linux: `$XDG_DATA_HOME/<id>` (when absolute), else `~/.local/share/<id>`
    /// - Windows: `%APPDATA%\<id>`, else `<home>\AppData\Roaming\<id>`
    ///
    /// Nothing is created here; see [`DataDir::create_all`]. An empty override is rejected.
    ///
    /// Deviation recorded in `core/crates/README.md` errata 2: the contract gives
    /// `-> DataDir`; the per-user lookup can fail, so this returns a `Result`.
    pub fn resolve(override_dir: Option<PathBuf>) -> Result<DataDir> {
        match override_dir {
            Some(root) => {
                if root.as_os_str().is_empty() {
                    return Err(PlatformError::InvalidArgument("empty data directory"));
                }
                Ok(DataDir { root })
            }
            None => {
                let home = home_dir().ok();
                let root =
                    per_user_data_dir(Os::current(), &|k| std::env::var_os(k), home.as_deref())
                        .ok_or(PlatformError::DirectoryUnavailable(
                            "per-user data directory",
                        ))?;
                Ok(DataDir { root })
            }
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `<data>/switchyard.sqlite3` (`schema.md` section 1).
    pub fn db_file(&self) -> PathBuf {
        self.root.join("switchyard.sqlite3")
    }

    /// `<data>/logs`.
    pub fn log_dir(&self) -> PathBuf {
        self.root.join("logs")
    }

    /// `<data>/run/<launch_id>`. Not created; see [`DataDir::create_runtime_dir`].
    pub fn runtime_dir(&self, launch_id: &str) -> PathBuf {
        self.root.join("run").join(launch_id)
    }

    /// `<data>/worktrees`.
    pub fn worktrees_dir(&self) -> PathBuf {
        self.root.join("worktrees")
    }

    /// `<data>/instruction-sources`: one bare git repository per instruction source URL
    /// (`commands.md` section 4.15). Not created here.
    pub fn instruction_sources_dir(&self) -> PathBuf {
        self.root.join("instruction-sources")
    }

    /// `<data>/title-run`: the empty working directory of the one-shot title run
    /// (`adapter.md` section 5.10). Not created here; see [`DataDir::create_title_run_dir`].
    pub fn title_run_dir(&self) -> PathBuf {
        self.root.join("title-run")
    }

    /// Creates `<data>/title-run` (mode 0700 on Unix) if missing and returns it. It stays
    /// empty: the run never writes there, and no project file is picked up from it.
    pub fn create_title_run_dir(&self) -> Result<PathBuf> {
        let dir = self.title_run_dir();
        create_private_dir_all(&dir)?;
        Ok(dir)
    }

    /// `<data>/attachments`: one folder per card inside (`commands.md` section 4.13).
    pub fn attachments_dir(&self) -> PathBuf {
        self.root.join("attachments")
    }

    /// `<data>/attachments/<card_id>`. Not created. `card_id` must be one plain path component.
    pub fn card_attachments_dir(&self, card_id: &str) -> Result<PathBuf> {
        let mut comps = Path::new(card_id).components();
        let single = matches!(comps.next(), Some(Component::Normal(_))) && comps.next().is_none();
        if !single {
            return Err(PlatformError::InvalidArgument(
                "card id is not a single path component",
            ));
        }
        Ok(self.attachments_dir().join(card_id))
    }

    /// Creates the root (private) and the `logs` directory.
    pub fn create_all(&self) -> Result<()> {
        create_private_dir_all(&self.root)?;
        create_private_dir_all(&self.log_dir())
    }

    /// Creates `<data>/run/<launch_id>` with mode 0700 on Unix. `launch_id` must be one
    /// plain path component (a UUID in practice), so it cannot climb out of `run`.
    pub fn create_runtime_dir(&self, launch_id: &str) -> Result<PathBuf> {
        let mut comps = Path::new(launch_id).components();
        let single = matches!(comps.next(), Some(Component::Normal(_))) && comps.next().is_none();
        if !single {
            return Err(PlatformError::InvalidArgument(
                "launch id is not a single path component",
            ));
        }
        let dir = self.runtime_dir(launch_id);
        create_private_dir_all(&dir)?;
        Ok(dir)
    }

    /// Removes every directory under `<data>/run` (`adapter.md` section 10: a crash leaves
    /// them). Returns how many entries were removed. A missing `run` directory is fine.
    pub fn remove_stale_runtime_dirs(&self) -> Result<usize> {
        let run = self.root.join("run");
        let entries = match fs::read_dir(&run) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(e.into()),
        };
        let mut removed = 0;
        for entry in entries {
            let path = entry?.path();
            // Symlinks are unlinked, never followed.
            let is_dir = fs::symlink_metadata(&path)?.file_type().is_dir();
            if is_dir {
                fs::remove_dir_all(&path)?;
            } else {
                fs::remove_file(&path)?;
            }
            removed += 1;
        }
        Ok(removed)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Os {
    Mac,
    Linux,
    Windows,
}

impl Os {
    pub(crate) fn current() -> Os {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        }
    }
}

/// Pure so every platform's rule is tested on every platform.
pub(crate) fn per_user_data_dir(
    os: Os,
    env: &dyn Fn(&str) -> Option<OsString>,
    home: Option<&Path>,
) -> Option<PathBuf> {
    let absolute_env = |key: &str| env(key).map(PathBuf::from).filter(|p| p.is_absolute());
    let base = match os {
        Os::Mac => home?.join("Library").join("Application Support"),
        Os::Linux => match absolute_env("XDG_DATA_HOME") {
            Some(dir) => dir,
            None => home?.join(".local").join("share"),
        },
        Os::Windows => match absolute_env("APPDATA") {
            Some(dir) => dir,
            None => home?.join("AppData").join("Roaming"),
        },
    };
    Some(base.join(APP_IDENTIFIER))
}

/// Creates `path` and missing parents. On Unix every directory created gets mode 0700. On
/// Windows the directory inherits the ACL of its parent (the per-user profile), which is
/// private to the user and administrators (U: not verified on Windows).
pub fn create_private_dir_all(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)?;
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(path)?;
    }
    Ok(())
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes `contents` to `path` so that only the current user can read it: mode 0600 on
/// Unix, set when the file is created (never wider, even for an instant). The write goes to
/// a sibling temporary file that is renamed over `path`, so a reader sees the old or the new
/// content, never a partial one, and a pre-existing file with a wider mode is replaced.
///
/// Windows (U, not run): the file inherits the ACL of its directory. No explicit ACL is set;
/// the data directory lives in the per-user profile. A stricter ACL needs `windows-sys`
/// security descriptors and is left until Windows is exercised.
pub fn write_private_file(path: &Path, contents: &[u8]) -> Result<()> {
    let name = path
        .file_name()
        .ok_or(PlatformError::InvalidArgument("path has no file name"))?;
    let mut tmp_name = OsString::from(".");
    tmp_name.push(name);
    tmp_name.push(format!(
        ".tmp-{}-{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let tmp = path.with_file_name(tmp_name);

    let result = (|| -> std::io::Result<()> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(result?)
}

/// Copies at most `limit + 1` bytes of `src` to `dst` (created or truncated, mode 0600 on Unix)
/// and returns how many were copied; a result above `limit` means the source is too large and
/// the caller removes `dst`.
pub fn copy_private_file_capped(src: &Path, dst: &Path, limit: u64) -> Result<u64> {
    use std::io::Read;
    let input = fs::File::open(src)?;
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut out = options.open(dst)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dst, fs::Permissions::from_mode(0o600))?;
    }
    let copied = std::io::copy(&mut input.take(limit.saturating_add(1)), &mut out)?;
    out.sync_all()?;
    Ok(copied)
}

/// Creates an empty file with mode 0600 if it does not exist, and tightens an existing
/// file to 0600. The database file goes through this before `switchyard-store` opens it
/// (`schema.md` section 1), because the store does not depend on this crate. SQLite gives
/// the `-wal` and `-shm` files the mode of the main file.
pub fn ensure_private_file(path: &Path) -> Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let _file = options.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// A form of `path` for equality tests between paths: absolute, symbolic links resolved,
/// `.` and `..` removed, and lower-cased when the volume is case-insensitive (always on
/// Windows; probed on Unix, with macOS defaulting to case-insensitive when the probe cannot
/// tell). A path that does not exist yet is resolved through its deepest existing ancestor.
/// The result is for comparison only: never display it, never pass it to a program.
pub fn canonical_for_compare(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path)?;
    let (base, tail) = split_existing(&absolute)?;
    let mut resolved = base;
    for part in tail.iter().rev() {
        match Path::new(part).components().next() {
            Some(Component::ParentDir) => {
                resolved.pop();
            }
            Some(Component::CurDir) | None => {}
            _ => resolved.push(part),
        }
    }
    if cfg!(windows) {
        resolved = strip_verbatim_prefix(&resolved);
    }
    if volume_is_case_insensitive(&resolved) {
        resolved = fold_case(&resolved);
    }
    Ok(resolved)
}

/// Canonicalises the deepest existing ancestor. Returns it with the components below it
/// (deepest first).
fn split_existing(absolute: &Path) -> Result<(PathBuf, Vec<OsString>)> {
    let mut current = absolute.to_path_buf();
    let mut tail = Vec::new();
    loop {
        match fs::canonicalize(&current) {
            Ok(real) => return Ok((real, tail)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let last = current.components().next_back();
                match last {
                    Some(Component::Normal(name)) => tail.push(name.to_os_string()),
                    Some(Component::ParentDir) => tail.push(OsString::from("..")),
                    Some(Component::CurDir) => {}
                    // Root or prefix that does not exist.
                    _ => return Err(e.into()),
                }
                if !current.pop() {
                    return Err(e.into());
                }
            }
            Err(e) => return Err(e.into()),
        }
    }
}

/// `\\?\C:\x` becomes `C:\x`, `\\?\UNC\srv\share` becomes `\\srv\share`. Other paths are
/// returned unchanged. Pure (string based), so it is tested on every platform.
pub(crate) fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let Some(s) = path.to_str() else {
        return path.to_path_buf();
    };
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = s.strip_prefix(r"\\?\") {
        let bytes = rest.as_bytes();
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

pub(crate) fn fold_case(path: &Path) -> PathBuf {
    match path.to_str() {
        Some(s) => PathBuf::from(s.to_lowercase()),
        None => path.to_path_buf(),
    }
}

fn volume_is_case_insensitive(existing_or_virtual: &Path) -> bool {
    if cfg!(windows) {
        return true;
    }
    probe_case_insensitive(existing_or_virtual).unwrap_or(cfg!(target_os = "macos"))
}

/// Asks the file system: does the same path with the case of its last lettered component
/// swapped name the same file? `None` when the probe cannot tell (nothing to swap, nothing
/// of the path exists, or not Unix).
pub(crate) fn probe_case_insensitive(path: &Path) -> Option<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // The deepest existing ancestor that has a lettered last component.
        let mut current = path.to_path_buf();
        loop {
            let name = current
                .file_name()
                .map(|n| n.to_string_lossy().into_owned());
            if let Some(name) = name
                && name.chars().any(char::is_alphabetic)
                && let Ok(original) = fs::symlink_metadata(&current)
            {
                let swapped: String = name
                    .chars()
                    .map(|c| {
                        if c.is_lowercase() {
                            c.to_uppercase().next().unwrap_or(c)
                        } else {
                            c.to_lowercase().next().unwrap_or(c)
                        }
                    })
                    .collect();
                if swapped == name {
                    // No cased letter to swap (for example CJK): try a shallower component.
                } else {
                    let alt = current.with_file_name(swapped);
                    return match fs::symlink_metadata(&alt) {
                        Ok(other) => {
                            Some(other.dev() == original.dev() && other.ino() == original.ino())
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(false),
                        Err(_) => None,
                    };
                }
            }
            if !current.pop() {
                return None;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// The user's home directory. Called only by the app binary (`AppCoreConfig.home_dir`).
pub fn home_dir() -> Result<PathBuf> {
    std::env::home_dir()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or(PlatformError::DirectoryUnavailable("home directory"))
}

/// The directory of the CLI's file-based managed settings (D: managed settings docs).
/// Called only by the app binary (`AppCoreConfig.managed_settings_dir`). The directory may
/// not exist.
pub fn managed_settings_dir() -> Result<PathBuf> {
    Ok(managed_settings_dir_for(Os::current()))
}

pub(crate) fn managed_settings_dir_for(os: Os) -> PathBuf {
    match os {
        Os::Mac => PathBuf::from("/Library/Application Support/ClaudeCode"),
        Os::Linux => PathBuf::from("/etc/claude-code"),
        Os::Windows => PathBuf::from(r"C:\Program Files\ClaudeCode"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(pairs: &[(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
        let pairs: Vec<_> = pairs.to_vec();
        move |k| {
            pairs
                .iter()
                .find(|(name, _)| *name == k)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[test]
    fn override_wins_and_derives_paths() {
        let dd = DataDir::resolve(Some(PathBuf::from("/tmp/sy-data"))).unwrap();
        assert_eq!(dd.root(), Path::new("/tmp/sy-data"));
        assert_eq!(dd.db_file(), Path::new("/tmp/sy-data/switchyard.sqlite3"));
        assert_eq!(dd.log_dir(), Path::new("/tmp/sy-data/logs"));
        assert_eq!(dd.runtime_dir("abc"), Path::new("/tmp/sy-data/run/abc"));
        assert_eq!(dd.worktrees_dir(), Path::new("/tmp/sy-data/worktrees"));
    }

    #[test]
    fn empty_override_is_rejected() {
        assert!(DataDir::resolve(Some(PathBuf::new())).is_err());
    }

    #[test]
    fn per_user_dirs_per_os() {
        let home = Path::new("/home/u");
        assert_eq!(
            per_user_data_dir(Os::Mac, &env_of(&[]), Some(home)).unwrap(),
            Path::new("/home/u/Library/Application Support/io.github.yontrack.switchyard")
        );
        assert_eq!(
            per_user_data_dir(Os::Linux, &env_of(&[]), Some(home)).unwrap(),
            Path::new("/home/u/.local/share/io.github.yontrack.switchyard")
        );
        assert_eq!(
            per_user_data_dir(
                Os::Linux,
                &env_of(&[("XDG_DATA_HOME", "/x/data")]),
                Some(home)
            )
            .unwrap(),
            Path::new("/x/data/io.github.yontrack.switchyard")
        );
        // A relative XDG_DATA_HOME is ignored, as the XDG specification says.
        assert_eq!(
            per_user_data_dir(Os::Linux, &env_of(&[("XDG_DATA_HOME", "rel")]), Some(home)).unwrap(),
            Path::new("/home/u/.local/share/io.github.yontrack.switchyard")
        );
        assert!(per_user_data_dir(Os::Mac, &env_of(&[]), None).is_none());
    }

    #[test]
    fn windows_data_dir_prefers_appdata() {
        let appdata = if cfg!(windows) {
            r"C:\Users\u\AppData\Roaming"
        } else {
            "/appdata"
        };
        let got = per_user_data_dir(
            Os::Windows,
            &|k| (k == "APPDATA").then(|| OsString::from(appdata)),
            Some(Path::new("/home/u")),
        )
        .unwrap();
        assert_eq!(got, Path::new(appdata).join(APP_IDENTIFIER));
        let fallback =
            per_user_data_dir(Os::Windows, &env_of(&[]), Some(Path::new("/home/u"))).unwrap();
        assert_eq!(
            fallback,
            Path::new("/home/u")
                .join("AppData")
                .join("Roaming")
                .join(APP_IDENTIFIER)
        );
    }

    #[test]
    fn managed_settings_dirs_match_the_contract() {
        assert_eq!(
            managed_settings_dir_for(Os::Mac),
            Path::new("/Library/Application Support/ClaudeCode")
        );
        assert_eq!(
            managed_settings_dir_for(Os::Linux),
            Path::new("/etc/claude-code")
        );
        assert_eq!(
            managed_settings_dir_for(Os::Windows),
            Path::new(r"C:\Program Files\ClaudeCode")
        );
    }

    #[test]
    fn verbatim_prefix_is_stripped() {
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\C:\Users\x")),
            Path::new(r"C:\Users\x")
        );
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\UNC\srv\share\x")),
            Path::new(r"\\srv\share\x")
        );
        assert_eq!(
            strip_verbatim_prefix(Path::new(r"\\?\Volume{1}\x")),
            Path::new(r"\\?\Volume{1}\x")
        );
        assert_eq!(strip_verbatim_prefix(Path::new("/a/b")), Path::new("/a/b"));
    }

    #[test]
    fn fold_lowercases() {
        assert_eq!(
            fold_case(Path::new("/Users/Me/Repo")),
            Path::new("/users/me/repo")
        );
    }

    #[test]
    fn runtime_dir_rejects_traversal() {
        let tmp = tempfile::tempdir().unwrap();
        let dd = DataDir::resolve(Some(tmp.path().to_path_buf())).unwrap();
        for bad in ["", "..", "a/b", "/abs", "."] {
            assert!(dd.create_runtime_dir(bad).is_err(), "{bad:?}");
        }
        let ok = dd.create_runtime_dir("0190-launch").unwrap();
        assert!(ok.is_dir());
    }

    #[test]
    fn stale_runtime_dirs_are_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let dd = DataDir::resolve(Some(tmp.path().to_path_buf())).unwrap();
        assert_eq!(dd.remove_stale_runtime_dirs().unwrap(), 0);
        let a = dd.create_runtime_dir("a").unwrap();
        dd.create_runtime_dir("b").unwrap();
        fs::write(a.join("token"), b"x").unwrap();
        assert_eq!(dd.remove_stale_runtime_dirs().unwrap(), 2);
        assert!(!a.exists());
        assert!(tmp.path().join("run").is_dir());
    }

    #[test]
    fn write_private_file_replaces_and_leaves_no_temp_files() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("token");
        write_private_file(&file, b"one").unwrap();
        write_private_file(&file, b"two").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"two");
        let names: Vec<_> = fs::read_dir(tmp.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![OsString::from("token")]);
    }

    #[cfg(unix)]
    #[test]
    fn private_modes_on_unix() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let tmp = tempfile::tempdir().unwrap();

        let file = tmp.path().join("secret");
        // A wider pre-existing file is replaced by a 0600 one.
        fs::write(&file, b"old").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        write_private_file(&file, b"new").unwrap();
        assert_eq!(mode(&file), 0o600);

        let db = tmp.path().join("db.sqlite3");
        ensure_private_file(&db).unwrap();
        assert_eq!(mode(&db), 0o600);
        fs::set_permissions(&db, fs::Permissions::from_mode(0o666)).unwrap();
        ensure_private_file(&db).unwrap();
        assert_eq!(mode(&db), 0o600);

        let dd = DataDir::resolve(Some(tmp.path().join("data"))).unwrap();
        dd.create_all().unwrap();
        assert_eq!(mode(dd.root()), 0o700);
        assert_eq!(mode(&dd.log_dir()), 0o700);
        let run = dd.create_runtime_dir("l1").unwrap();
        assert_eq!(mode(&run), 0o700);
        assert_eq!(mode(&dd.root().join("run")), 0o700);
    }

    #[cfg(unix)]
    #[test]
    fn canonical_resolves_symlinks_dotdot_and_missing_tails() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real");
        fs::create_dir(&real).unwrap();
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let a = canonical_for_compare(&real).unwrap();
        assert_eq!(canonical_for_compare(&link).unwrap(), a);
        assert_eq!(canonical_for_compare(&link.join("x/../.")).unwrap(), a);
        assert_eq!(
            canonical_for_compare(&real.join("sub/./deeper/..")).unwrap(),
            a.join("sub")
        );
        // Trailing slash and relative forms.
        let with_slash = PathBuf::from(format!("{}/", real.display()));
        assert_eq!(canonical_for_compare(&with_slash).unwrap(), a);
        // A path below a symlink that does not exist yet.
        assert_eq!(
            canonical_for_compare(&link.join("new")).unwrap(),
            a.join("new")
        );
    }

    #[cfg(unix)]
    #[test]
    fn case_probe_agrees_with_the_file_system() {
        let tmp = tempfile::tempdir().unwrap();
        let lower = tmp.path().join("probe-case");
        fs::write(&lower, b"").unwrap();
        let insensitive = tmp.path().join("PROBE-CASE").exists();
        assert_eq!(probe_case_insensitive(&lower), Some(insensitive));
        let a = canonical_for_compare(&lower).unwrap();
        let b = canonical_for_compare(&tmp.path().join("PROBE-CASE")).unwrap();
        assert_eq!(a == b, insensitive);
    }

    #[test]
    fn home_dir_is_not_empty() {
        // The test environment always has a home; the function must not return "".
        if let Ok(h) = home_dir() {
            assert!(!h.as_os_str().is_empty());
        }
    }
}
