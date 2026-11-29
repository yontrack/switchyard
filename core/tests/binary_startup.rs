//! Start-up of the real binary, not the mock runtime: it must start on a fresh data directory,
//! create its files and stay alive; refuse an unusable data directory with one clear line on
//! stderr and no panic; and refuse a second instance.
//!
//! The executables under test: the Cargo-built `switchyard` (always present for these tests) and,
//! when `tauri build --debug --bundles app` has been run, the bundle's executable. The bundle is
//! never built here; its tests are skipped with a message when it is missing.
//!
//! The app runs in test mode (the fake CLI as the only agent, a temporary data directory and
//! home), so it never probes or starts a real `claude`. Starting it opens its window on the
//! desktop of a logged-in session; nothing drives or captures it.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(60);
/// How often the state of a process or a file is looked at: a polling interval, never an
/// assumption about how long something takes (every wait has a condition and a deadline).
const POLL: Duration = Duration::from_millis(20);
const STARTED: &str = "switchyard started";

fn cargo_binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_switchyard"))
}

/// The executable inside a debug bundle, next to the Cargo-built binary's directory.
/// These tests launch the real app, which opens a window on the desktop and, when the test
/// kills it, makes macOS offer to "reopen its windows" at the next launch. They therefore run
/// only when `SWITCHYARD_GUI_TESTS=1` is set, as CI does. Never on a developer's desktop by
/// default.
fn gui_tests_enabled() -> bool {
    let on = std::env::var_os("SWITCHYARD_GUI_TESTS").is_some_and(|v| v == "1");
    if !on {
        eprintln!("SKIPPED: set SWITCHYARD_GUI_TESTS=1 to launch the real app");
    }
    on
}

fn bundle_binary() -> PathBuf {
    cargo_binary()
        .parent()
        .unwrap()
        .join("bundle/macos/Switchyard.app/Contents/MacOS/switchyard")
}

fn fake_cli() -> PathBuf {
    let name = if cfg!(windows) {
        "switchyard-fake-cli.exe"
    } else {
        "switchyard-fake-cli"
    };
    cargo_binary()
        .ancestors()
        .skip(1)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
        .unwrap_or_else(|| {
            panic!("switchyard-fake-cli is not built; run `cargo build -p switchyard-fake-cli`")
        })
}

struct Run {
    tmp: tempfile::TempDir,
    exe: PathBuf,
}

impl Run {
    fn new(exe: PathBuf) -> Run {
        let tmp = tempfile::Builder::new()
            .prefix("sy-start-")
            .tempdir()
            .expect("temp dir");
        for dir in ["home", "tmp"] {
            fs::create_dir_all(tmp.path().join(dir)).unwrap();
        }
        Run { tmp, exe }
    }

    fn root(&self) -> PathBuf {
        self.tmp.path().canonicalize().unwrap()
    }

    /// Spawns the app on `data`, stderr into `stderr-<n>.txt`.
    fn spawn(&self, data: &Path, n: u32) -> (Child, PathBuf) {
        let stderr_path = self.root().join(format!("stderr-{n}.txt"));
        let stderr = fs::File::create(&stderr_path).unwrap();
        let root = self.root();
        let child = Command::new(&self.exe)
            .args([
                "-ApplePersistenceIgnoreState",
                "YES",
                "-NSQuitAlwaysKeepsWindows",
                "NO",
            ])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", root.join("home"))
            .env("TMPDIR", root.join("tmp"))
            .env("SWITCHYARD_TEST_MODE", "1")
            .env("SWITCHYARD_FAKE_CLI", fake_cli())
            .env("SWITCHYARD_DATA_DIR", data)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(stderr)
            .spawn()
            .unwrap_or_else(|e| panic!("cannot spawn {}: {e}", self.exe.display()));
        (child, stderr_path)
    }
}

/// Kills the child on drop, so a failed assertion never leaves an app running.
struct Guard(Child);

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Waits for the child to exit.
fn wait_exit(child: &mut Child) -> ExitStatus {
    let deadline = Instant::now() + WAIT;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(Instant::now() < deadline, "the app did not exit in time");
        std::thread::sleep(POLL);
    }
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                found.push(path);
            }
        }
    }
    found
}

fn log_says_started(data: &Path) -> bool {
    files_under(data)
        .iter()
        .filter(|p| {
            p.extension().is_some_and(|e| e == "log") || p.to_string_lossy().contains("log")
        })
        .any(|p| fs::read_to_string(p).is_ok_and(|text| text.contains(STARTED)))
}

/// Waits until the app has logged that it started, failing at once if it exits first.
fn wait_started(child: &mut Child, data: &Path, stderr: &Path) {
    let deadline = Instant::now() + WAIT;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            panic!(
                "the app exited ({status}) before it started; stderr: {}",
                fs::read_to_string(stderr).unwrap_or_default()
            );
        }
        if log_says_started(data) {
            return;
        }
        assert!(Instant::now() < deadline, "the app did not start in time");
        std::thread::sleep(POLL);
    }
}

/// No panic: no `panicked at`, no backtrace, no Tauri set-up panic text.
fn assert_no_panic(stderr: &str) {
    for marker in [
        "panicked",
        "RUST_BACKTRACE",
        "stack backtrace",
        "Failed to setup",
    ] {
        assert!(!stderr.contains(marker), "a panic on stderr: {stderr}");
    }
}

/// The executables to run: the Cargo build, and the bundle when it exists.
fn executables() -> Vec<PathBuf> {
    let mut found = vec![cargo_binary()];
    let bundle = bundle_binary();
    if bundle.is_file() {
        found.push(bundle);
    } else {
        eprintln!(
            "SKIPPED for the bundle: {} does not exist (run `npm run build:debug`); \
             only the Cargo-built binary is tested",
            bundle.display()
        );
    }
    found
}

#[test]
fn the_app_starts_creates_its_files_and_stays_alive() {
    if !gui_tests_enabled() {
        return;
    }
    for exe in executables() {
        let run = Run::new(exe);
        let data = run.root().join("data");
        let (child, stderr) = run.spawn(&data, 1);
        let mut app = Guard(child);
        wait_started(&mut app.0, &data, &stderr);
        // Its files exist: the database with its schema and the log.
        let files = files_under(&data);
        assert!(
            files
                .iter()
                .any(|p| p.extension().is_some_and(|e| e == "sqlite3")),
            "no database file in {files:?}"
        );
        assert!(app.0.try_wait().unwrap().is_none(), "the app exited");
        assert_no_panic(&fs::read_to_string(&stderr).unwrap_or_default());
        // Killed, not asked to quit: a hard stop must leave a database the next start accepts.
        app.0.kill().unwrap();
        app.0.wait().unwrap();
        let (child, stderr) = run.spawn(&data, 2);
        let mut again = Guard(child);
        wait_started(&mut again.0, &data, &stderr);
        assert_no_panic(&fs::read_to_string(&stderr).unwrap_or_default());
    }
}

#[test]
fn the_relay_is_beside_the_executable() {
    if !gui_tests_enabled() {
        return;
    }
    for exe in executables() {
        let name = if cfg!(windows) {
            "switchyard-relay.exe"
        } else {
            "switchyard-relay"
        };
        let relay = exe.parent().unwrap().join(name);
        assert!(
            relay.is_file(),
            "{} is missing: every session would fail with spawnFailed",
            relay.display()
        );
    }
}

#[cfg(unix)]
#[test]
fn an_unwritable_data_directory_is_one_clear_line_and_no_panic() {
    if !gui_tests_enabled() {
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    for exe in executables() {
        let run = Run::new(exe);
        let locked = run.root().join("locked");
        fs::create_dir_all(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
        // A process running as root ignores the mode: then the premise is false.
        if fs::create_dir(locked.join("probe")).is_ok() {
            eprintln!("SKIPPED: the mode is not enforced for this user (running as root?)");
            fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
            continue;
        }
        let (mut child, stderr_path) = run.spawn(&locked.join("data"), 1);
        let status = wait_exit(&mut child);
        let stderr = fs::read_to_string(&stderr_path).unwrap();
        // Restore the mode before asserting, so the temporary directory can be removed.
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(
            !status.success(),
            "the app started on an unwritable directory"
        );
        assert_no_panic(&stderr);
        let lines: Vec<&str> = stderr.lines().filter(|l| !l.trim().is_empty()).collect();
        assert_eq!(
            lines.len(),
            1,
            "expected one line on stderr, got: {stderr:?}"
        );
        assert!(
            lines[0].to_lowercase().contains("data"),
            "the line does not say what is wrong: {}",
            lines[0]
        );
    }
}

#[test]
fn a_data_directory_that_is_a_file_is_refused_the_same_way() {
    if !gui_tests_enabled() {
        return;
    }
    for exe in executables() {
        let run = Run::new(exe);
        let file = run.root().join("not-a-directory");
        fs::write(&file, b"x").unwrap();
        let (mut child, stderr_path) = run.spawn(&file, 1);
        let status = wait_exit(&mut child);
        let stderr = fs::read_to_string(&stderr_path).unwrap();
        assert!(!status.success());
        assert_no_panic(&stderr);
        assert_eq!(
            stderr.lines().filter(|l| !l.trim().is_empty()).count(),
            1,
            "expected one line on stderr, got: {stderr:?}"
        );
    }
}

#[test]
fn a_second_instance_exits_with_its_message_and_leaves_the_first_alone() {
    if !gui_tests_enabled() {
        return;
    }
    for exe in executables() {
        let run = Run::new(exe);
        let data = run.root().join("data");
        let (child, first_stderr) = run.spawn(&data, 1);
        let mut first = Guard(child);
        wait_started(&mut first.0, &data, &first_stderr);

        let (mut second, second_stderr) = run.spawn(&data, 2);
        let status = wait_exit(&mut second);
        let stderr = fs::read_to_string(&second_stderr).unwrap();
        assert!(!status.success(), "a second instance started");
        assert_no_panic(&stderr);
        assert_eq!(
            stderr.trim(),
            "Switchyard is already running on this data directory."
        );
        assert!(
            first.0.try_wait().unwrap().is_none(),
            "the first instance died"
        );
    }
}

#[test]
fn a_refused_configuration_exits_with_code_2_and_one_line() {
    if !gui_tests_enabled() {
        return;
    }
    let run = Run::new(cargo_binary());
    let root = run.root();
    // Test mode without a fake CLI, and a relative data directory: both refused before any
    // window exists (`commands.md` section 5).
    for (n, vars) in [
        (1, vec![("SWITCHYARD_TEST_MODE", OsString::from("1"))]),
        (
            2,
            vec![("SWITCHYARD_DATA_DIR", OsString::from("relative/dir"))],
        ),
    ] {
        let stderr_path = root.join(format!("refused-{n}.txt"));
        let mut command = Command::new(cargo_binary());
        command
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", root.join("home"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(fs::File::create(&stderr_path).unwrap());
        for (k, v) in vars {
            command.env(k, v);
        }
        let status = wait_exit(&mut command.spawn().unwrap());
        assert_eq!(status.code(), Some(2));
        let stderr = fs::read_to_string(&stderr_path).unwrap();
        assert_no_panic(&stderr);
        assert_eq!(stderr.lines().count(), 1, "{stderr:?}");
        assert!(stderr.starts_with("switchyard: "));
    }
}
