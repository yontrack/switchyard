//! Login PATH, program resolution and the child environment allowlist (`adapter.md` section 9, `env`).

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::process::run_capture;
use crate::{PlatformError, Result};

/// Time allowed to the login shell to print its PATH (`adapter.md` section 9).
pub const LOGIN_SHELL_TIMEOUT: Duration = Duration::from_secs(3);

const PATH_START: &str = "__SWITCHYARD_PATH_START__";
const PATH_END: &str = "__SWITCHYARD_PATH_END__";

/// Directories added to the current PATH when the login shell cannot be used. A macOS app
/// launched from Finder has a minimal PATH without the Homebrew prefixes.
const FALLBACK_DIRS: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin"];

/// PATH captured once at start-up from the user's login shell.
///
/// macOS and Linux: runs `$SHELL -l -c` (`/bin/sh` when `SHELL` is unset or not absolute) with a
/// small environment, prints PATH between markers so noise from rc files is ignored, and
/// gives it 3 s. On any failure (timeout, non-zero exit, no markers, empty PATH) the
/// fallback is the current PATH plus `/opt/homebrew/bin`, `/usr/local/bin` and
/// `<home>/.local/bin`.
///
/// Windows: the current process PATH unchanged (no login shell; U).
///
/// The app does not call this when `AppCoreConfig.path_override` is set.
pub fn login_path(home: &Path) -> Result<OsString> {
    if cfg!(windows) {
        return Ok(std::env::var_os("PATH").unwrap_or_default());
    }
    let shell = std::env::var_os("SHELL")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| PathBuf::from("/bin/sh"));
    login_path_with(&shell, home, std::env::var_os("PATH"), LOGIN_SHELL_TIMEOUT)
}

/// [`login_path`] with its inputs injected, for tests.
pub fn login_path_with(
    shell: &Path,
    home: &Path,
    current_path: Option<OsString>,
    timeout: Duration,
) -> Result<OsString> {
    if let Some(captured) = capture_from_login_shell(shell, home, timeout) {
        return Ok(captured);
    }
    fallback_path(current_path.as_deref(), home)
}

fn capture_from_login_shell(shell: &Path, home: &Path, timeout: Duration) -> Option<OsString> {
    let mut env: Vec<(OsString, OsString)> = vec![
        ("HOME".into(), home.as_os_str().to_owned()),
        ("SHELL".into(), shell.as_os_str().to_owned()),
    ];
    // Login shells read rc files that may expect USER and LANG.
    for key in ["USER", "LOGNAME", "LANG"] {
        if let Some(v) = std::env::var_os(key) {
            env.push((key.into(), v));
        }
    }
    let script = format!("printf '%s%s%s' '{PATH_START}' \"$PATH\" '{PATH_END}'");
    let args = [
        OsString::from("-l"),
        OsString::from("-c"),
        OsString::from(script),
    ];
    let out = run_capture(shell, &args, &env, Some(home), timeout).ok()?;
    if out.exit.code != Some(0) {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    // The last marker pair, in case an rc file printed one by accident.
    let end = text.rfind(PATH_END)?;
    let start = text[..end].rfind(PATH_START)? + PATH_START.len();
    let path = &text[start..end];
    (!path.is_empty()).then(|| OsString::from(path))
}

fn fallback_path(current: Option<&OsStr>, home: &Path) -> Result<OsString> {
    let mut dirs: Vec<PathBuf> = current
        .map(|p| std::env::split_paths(p).collect())
        .unwrap_or_default();
    let extras = FALLBACK_DIRS
        .iter()
        .map(PathBuf::from)
        .chain(std::iter::once(home.join(".local").join("bin")));
    for extra in extras {
        if !dirs.contains(&extra) {
            dirs.push(extra);
        }
    }
    std::env::join_paths(dirs)
        .map_err(|_| PlatformError::InvalidArgument("PATH entry contains the separator"))
}

/// Finds `name` on `path`. A name with a path separator is checked as it is. PATHEXT
/// applies on Windows. Empty PATH entries are skipped (never the current directory).
/// Only regular files that are executable (any execute bit on Unix) match.
pub fn resolve_program(name: &str, path: &OsStr) -> Option<PathBuf> {
    let pathext = if cfg!(windows) {
        Some(pathext_from_env())
    } else {
        None
    };
    resolve_program_with(name, path, pathext.as_deref())
}

fn pathext_from_env() -> Vec<String> {
    let raw = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string());
    raw.split(';')
        .filter(|e| !e.is_empty())
        .map(str::to_string)
        .collect()
}

/// `pathext = Some(list)` selects the Windows rules.
pub(crate) fn resolve_program_with(
    name: &str,
    path: &OsStr,
    pathext: Option<&[String]>,
) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    let has_separator = name.contains('/') || (pathext.is_some() && name.contains('\\'));
    let candidates_in = |dir: &Path| -> Vec<PathBuf> { candidates(dir, name, pathext) };
    if has_separator {
        let p = Path::new(name);
        let dir = p.parent().unwrap_or_else(|| Path::new(""));
        let file = p.file_name()?.to_str()?;
        return candidates(dir, file, pathext)
            .into_iter()
            .find(|c| is_executable_file(c));
    }
    std::env::split_paths(path)
        .filter(|d| !d.as_os_str().is_empty())
        .flat_map(|d| candidates_in(&d))
        .find(|c| is_executable_file(c))
}

fn candidates(dir: &Path, name: &str, pathext: Option<&[String]>) -> Vec<PathBuf> {
    match pathext {
        None => vec![dir.join(name)],
        Some(exts) => {
            let lower = name.to_lowercase();
            let mut out = Vec::new();
            // A name that already ends in a known extension is tried as it is first.
            if exts.iter().any(|e| lower.ends_with(&e.to_lowercase())) {
                out.push(dir.join(name));
            }
            out.extend(exts.iter().map(|e| dir.join(format!("{name}{e}"))));
            out
        }
    }
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// Variables passed to every child on every platform (O, spike section 1).
const ALLOW_COMMON: &[&str] = &["HOME", "USER", "LOGNAME", "SHELL", "LANG", "TMPDIR"];
/// Passed through when set (U: not in the spike). Lower-case forms are included.
const ALLOW_NETWORK: &[&str] = &[
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NODE_EXTRA_CA_CERTS",
];
/// Windows only (U).
const ALLOW_WINDOWS: &[&str] = &[
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
    "SystemRoot",
    "PATHEXT",
    "COMSPEC",
    "TEMP",
    "TMP",
    "USERNAME",
    "HOMEDRIVE",
    "HOMEPATH",
];

/// Never passed, whatever the allowlist says (`adapter.md` section 9). Checked first.
pub(crate) fn is_denied(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    upper == "CLAUDECODE"
        || upper.starts_with("CLAUDE_CODE_")
        || upper.starts_with("ANTHROPIC_")
        || upper.starts_with("SWITCHYARD_")
}

fn is_allowed(name: &str, windows: bool) -> bool {
    let eq = |a: &&str| {
        if windows {
            a.eq_ignore_ascii_case(name)
        } else {
            *a == name
        }
    };
    ALLOW_COMMON.iter().any(eq)
        || ALLOW_NETWORK.iter().any(eq)
        || (windows && ALLOW_WINDOWS.iter().any(eq))
        || (!windows && name.starts_with("LC_"))
}

/// Applies the allowlist to `parent_env` (`AppCoreConfig.parent_env`) and sets `PATH` to
/// `path`. Order follows `parent_env`, `PATH` comes last. The first of two equal names wins.
/// Names that are not UTF-8 are dropped.
pub fn child_env(parent_env: &[(OsString, OsString)], path: &OsStr) -> Vec<(OsString, OsString)> {
    child_env_for(parent_env, path, cfg!(windows))
}

pub(crate) fn child_env_for(
    parent_env: &[(OsString, OsString)],
    path: &OsStr,
    windows: bool,
) -> Vec<(OsString, OsString)> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for (key, value) in parent_env {
        let Some(name) = key.to_str() else { continue };
        if name.eq_ignore_ascii_case("PATH") || is_denied(name) || !is_allowed(name, windows) {
            continue;
        }
        let id = if windows {
            name.to_ascii_uppercase()
        } else {
            name.to_string()
        };
        if seen.insert(id) {
            out.push((key.clone(), value.clone()));
        }
    }
    out.push((OsString::from("PATH"), path.to_owned()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(items: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        items
            .iter()
            .map(|(k, v)| (OsString::from(k), OsString::from(v)))
            .collect()
    }

    fn keys(env: &[(OsString, OsString)]) -> Vec<String> {
        env.iter()
            .map(|(k, _)| k.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn allowlist_keeps_only_the_contract_names() {
        let parent = pairs(&[
            ("HOME", "/h"),
            ("USER", "u"),
            ("LOGNAME", "u"),
            ("SHELL", "/bin/zsh"),
            ("LANG", "en_US.UTF-8"),
            ("LC_ALL", "C"),
            ("LC_CTYPE", "UTF-8"),
            ("TMPDIR", "/tmp"),
            ("PATH", "/parent/path"),
            ("HTTPS_proxy_not", "x"),
            ("https_proxy", "http://p"),
            ("NO_PROXY", "localhost"),
            ("SSL_CERT_FILE", "/c.pem"),
            ("NODE_EXTRA_CA_CERTS", "/n.pem"),
            ("AWS_SECRET_ACCESS_KEY", "s"),
            ("EDITOR", "vi"),
            ("USERPROFILE", "C:/u"),
        ]);
        let env = child_env_for(&parent, OsStr::new("/login/path"), false);
        assert_eq!(
            keys(&env),
            [
                "HOME",
                "USER",
                "LOGNAME",
                "SHELL",
                "LANG",
                "LC_ALL",
                "LC_CTYPE",
                "TMPDIR",
                "https_proxy",
                "NO_PROXY",
                "SSL_CERT_FILE",
                "NODE_EXTRA_CA_CERTS",
                "PATH"
            ]
        );
        let path = env.last().unwrap();
        assert_eq!(path.1, OsString::from("/login/path"));
    }

    #[test]
    fn never_passed_names_are_dropped() {
        let parent = pairs(&[
            ("CLAUDECODE", "1"),
            ("CLAUDE_CODE_CHILD_SESSION", "1"),
            ("CLAUDE_CODE_ENTRYPOINT", "cli"),
            ("ANTHROPIC_API_KEY", "k"),
            ("ANTHROPIC_BASE_URL", "u"),
            ("SWITCHYARD_DATA_DIR", "/d"),
            ("SWITCHYARD_CARD_ID", "c"),
            ("HOME", "/h"),
        ]);
        for windows in [false, true] {
            let env = child_env_for(&parent, OsStr::new("p"), windows);
            assert_eq!(keys(&env), ["HOME", "PATH"], "windows={windows}");
        }
    }

    #[test]
    fn claude_config_dir_from_the_parent_is_dropped() {
        let parent = pairs(&[("CLAUDE_CONFIG_DIR", "/elsewhere"), ("HOME", "/h")]);
        for windows in [false, true] {
            let env = child_env_for(&parent, OsStr::new("p"), windows);
            assert_eq!(keys(&env), ["HOME", "PATH"], "windows={windows}");
        }
    }

    #[test]
    fn windows_extras_and_case_insensitivity() {
        let parent = pairs(&[
            ("SystemRoot", "C:\\Windows"),
            ("Path", "C:\\parent"),
            ("userprofile", "C:\\Users\\u"),
            ("ComSpec", "cmd.exe"),
            ("Temp", "C:\\t"),
            ("TEMP", "C:\\dupe"),
            ("LC_ALL", "C"),
            ("Claude_Code_X", "1"),
        ]);
        let env = child_env_for(&parent, OsStr::new("C:\\login"), true);
        assert_eq!(
            keys(&env),
            ["SystemRoot", "userprofile", "ComSpec", "Temp", "PATH"]
        );
        // On Unix the Windows names mean nothing.
        let unix = child_env_for(
            &pairs(&[("SystemRoot", "x"), ("TEMP", "y")]),
            OsStr::new("p"),
            false,
        );
        assert_eq!(keys(&unix), ["PATH"]);
    }

    #[test]
    fn path_is_always_set_even_if_the_parent_has_none() {
        let env = child_env_for(&[], OsStr::new("/only"), false);
        assert_eq!(env, pairs(&[("PATH", "/only")]));
    }

    #[test]
    fn fallback_path_appends_the_known_dirs_once() {
        let got = fallback_path(
            Some(OsStr::new("/usr/bin:/usr/local/bin")),
            Path::new("/home/u"),
        )
        .unwrap();
        let dirs: Vec<PathBuf> = std::env::split_paths(&got).collect();
        assert_eq!(
            dirs,
            [
                "/usr/bin",
                "/usr/local/bin",
                "/opt/homebrew/bin",
                "/home/u/.local/bin"
            ]
            .map(PathBuf::from)
        );
        let none = fallback_path(None, Path::new("/home/u")).unwrap();
        assert_eq!(std::env::split_paths(&none).count(), 3);
    }

    #[test]
    fn pathext_candidates() {
        let exts = vec![".COM".to_string(), ".EXE".to_string(), ".CMD".to_string()];
        let c = candidates(Path::new("d"), "claude", Some(&exts));
        assert_eq!(
            c,
            ["d/claude.COM", "d/claude.EXE", "d/claude.CMD"].map(PathBuf::from)
        );
        let c = candidates(Path::new("d"), "claude.exe", Some(&exts));
        assert_eq!(c[0], PathBuf::from("d/claude.exe"));
        assert_eq!(c.len(), 4);
        assert_eq!(
            candidates(Path::new("d"), "claude", None),
            [PathBuf::from("d/claude")]
        );
    }

    #[cfg(unix)]
    mod unix {
        use super::*;
        use std::os::unix::fs::PermissionsExt;

        fn script(dir: &Path, name: &str, body: &str, mode: u32) -> PathBuf {
            let p = dir.join(name);
            std::fs::write(&p, body).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
            p
        }

        #[test]
        fn resolve_program_searches_path_in_order_and_needs_the_execute_bit() {
            let tmp = tempfile::tempdir().unwrap();
            let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
            std::fs::create_dir_all(&a).unwrap();
            std::fs::create_dir_all(&b).unwrap();
            script(&a, "tool", "", 0o644); // not executable: skipped
            let in_b = script(&b, "tool", "", 0o755);
            let path = std::env::join_paths([&a, &b]).unwrap();
            assert_eq!(resolve_program("tool", &path), Some(in_b.clone()));
            let in_a = script(&a, "tool", "", 0o755);
            assert_eq!(resolve_program("tool", &path), Some(in_a));
            assert_eq!(resolve_program("missing", &path), None);
            assert_eq!(resolve_program("", &path), None);
            // A directory named like the program is not a program.
            std::fs::create_dir(a.join("dir")).unwrap();
            assert_eq!(resolve_program("dir", &path), None);
            // A name with a separator is checked as given, not searched.
            assert_eq!(
                resolve_program(in_b.to_str().unwrap(), OsStr::new("")),
                Some(in_b)
            );
            // Empty PATH entries never mean the current directory.
            assert_eq!(resolve_program("tool", OsStr::new("")), None);
        }

        #[test]
        fn login_path_takes_the_text_between_the_markers() {
            let tmp = tempfile::tempdir().unwrap();
            // A fake login shell: prints noise like an rc file, then runs the -c script
            // with a fixed PATH.
            let shell = script(
                tmp.path(),
                "fakesh",
                "#!/bin/sh\necho noise-from-rc-file\nPATH=/captured/bin:/other\nshift; shift\neval \"$1\"\n",
                0o755,
            );
            let got = login_path_with(
                &shell,
                tmp.path(),
                Some("/cur".into()),
                Duration::from_secs(10),
            )
            .unwrap();
            assert_eq!(got, OsString::from("/captured/bin:/other"));
        }

        #[test]
        fn login_path_falls_back_when_the_shell_fails_or_is_missing() {
            let tmp = tempfile::tempdir().unwrap();
            let failing = script(tmp.path(), "failsh", "#!/bin/sh\nexit 3\n", 0o755);
            let silent = script(
                tmp.path(),
                "silentsh",
                "#!/bin/sh\necho nothing useful\n",
                0o755,
            );
            let missing = tmp.path().join("nope");
            for shell in [failing, silent, missing] {
                let got = login_path_with(
                    &shell,
                    tmp.path(),
                    Some("/cur".into()),
                    Duration::from_secs(10),
                )
                .unwrap();
                let dirs: Vec<PathBuf> = std::env::split_paths(&got).collect();
                assert_eq!(dirs[0], PathBuf::from("/cur"));
                assert!(dirs.contains(&PathBuf::from("/opt/homebrew/bin")));
                assert!(dirs.contains(&tmp.path().join(".local").join("bin")));
            }
        }

        #[test]
        fn login_path_falls_back_on_timeout() {
            let tmp = tempfile::tempdir().unwrap();
            let slow = script(tmp.path(), "slowsh", "#!/bin/sh\nexec sleep 30\n", 0o755);
            let got = login_path_with(
                &slow,
                tmp.path(),
                Some("/cur".into()),
                Duration::from_millis(300),
            )
            .unwrap();
            assert!(std::env::split_paths(&got).next() == Some(PathBuf::from("/cur")));
        }
    }
}
