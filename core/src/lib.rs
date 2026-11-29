//! Switchyard core: the Tauri application shell, a thin wrapper over `switchyard-app`.
//!
//! One `#[tauri::command]` per contract command (`commands.rs`), events through Tauri's
//! emitter, the terminal `Channel` as the frame sink, the notification and dialog plugins
//! behind `SystemNotifier` and `Dialogs`, and the window close and quit flow (`commands.md`
//! section 4.1). All behaviour lives in `switchyard-app`.
//!
//! The UI chooses between this core and its mock with `VITE_SWITCHYARD_CORE` (`README.md`
//! section 5); the commands are registered either way.

pub mod commands;
mod frames;
mod host;
pub mod startup;

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use switchyard_app::{
    AppCore, AppCoreConfig, ClockSource, Dialogs, SystemNotifier, logging::RotatingLog,
};
use tauri::{AppHandle, Manager, RunEvent, Runtime, WindowEvent};

use host::{TauriDialogs, TauriEvents, TauriNotifier};
use startup::{relay_program_next_to, startup_from_env};

/// Exit code of a refused start (`commands.md` section 5).
const EXIT_REFUSED: i32 = 2;

fn install_logging(log_dir: &std::path::Path) {
    let Ok(file) = RotatingLog::open(log_dir) else {
        return;
    };
    let _ = tracing_subscriber::fmt()
        .with_writer(move || file.clone())
        .with_ansi(false)
        .with_max_level(tracing::Level::INFO)
        .try_init();
}

/// What a test may replace when it builds the real app on the mock runtime. Every field
/// `None` is the production behaviour; [`run`] passes the default.
#[derive(Default)]
pub struct Overrides {
    /// Instead of the relay next to the executable.
    pub relay_program: Option<PathBuf>,
    /// Instead of `std::env::vars_os()`.
    pub parent_env: Option<Vec<(OsString, OsString)>>,
    /// Instead of the login-shell PATH.
    pub path_override: Option<OsString>,
    /// Instead of the real home directory.
    pub home_dir: Option<PathBuf>,
    /// Instead of the notification plugin (which would show a real desktop notification).
    pub notifier: Option<Arc<dyn SystemNotifier>>,
    /// Instead of the dialog plugin (which would open a real folder picker).
    pub dialogs: Option<Arc<dyn Dialogs>>,
    /// Instead of `AppHandle::exit` (the mock runtime has no way to exit).
    pub exit: Option<Arc<dyn Fn(i32) + Send + Sync>>,
}

/// How the app ends the process once the quit flow has decided to: `AppHandle::exit`, or a test
/// double. Managed state, read by `app_quit` and the window-close path.
pub struct AppExit(Arc<dyn Fn(i32) + Send + Sync>);

impl AppExit {
    pub fn exit(&self, code: i32) {
        (self.0)(code);
    }
}

/// Builds the `AppCoreConfig` the app binary uses: `SWITCHYARD_DATA_DIR` or the per-user
/// directory, the relay next to the executable, the real environment, no PATH override, the
/// real home and managed-settings directories, the system clock.
fn build_config<R: Runtime>(
    app: &AppHandle<R>,
    startup: startup::Startup,
    overrides: Overrides,
) -> Result<AppCoreConfig, Box<dyn std::error::Error>> {
    let data = switchyard_platform::paths::DataDir::resolve(startup.data_dir)?;
    let relay_program = match overrides.relay_program {
        Some(path) => path,
        None => relay_program_next_to(&std::env::current_exe()?),
    };
    let home_dir = match overrides.home_dir {
        Some(home) => home,
        None => switchyard_platform::paths::home_dir()?,
    };
    Ok(AppCoreConfig {
        data_dir: data.root().to_path_buf(),
        relay_program,
        parent_env: overrides
            .parent_env
            .unwrap_or_else(|| std::env::vars_os().collect()),
        path_override: overrides.path_override,
        home_dir,
        managed_settings_dir: switchyard_platform::paths::managed_settings_dir().ok(),
        agent_policy: startup.policy,
        clock: ClockSource::System,
        events: Arc::new(TauriEvents(app.clone())),
        notifier: overrides
            .notifier
            .unwrap_or_else(|| Arc::new(TauriNotifier(app.clone()))),
        dialogs: overrides
            .dialogs
            .unwrap_or_else(|| Arc::new(TauriDialogs(app.clone()))),
    })
}

/// The window close and Cmd-Q path (`commands.md` section 4.1): with no live session the app
/// exits; otherwise the core asks the UI (`sy:quit-requested`) and the UI answers with
/// `app_quit`.
pub fn request_quit<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let core = app.state::<AppCore>();
        if core.request_quit().await {
            app.state::<AppExit>().exit(0);
        }
    });
}

/// A start that cannot go on (an unusable data directory, a database that will not open): one
/// line on stderr, exit code 1, no panic and no backtrace. Called from the set-up hook, where an
/// error return would be turned into a panic by Tauri.
fn refuse_to_start(reason: &str) -> ! {
    let one_line = reason.split_whitespace().collect::<Vec<_>>().join(" ");
    eprintln!("Switchyard could not start: {one_line}");
    std::process::exit(1);
}

/// The window gained or lost focus (for `sy:focus-card`, `events.md` section 3).
pub fn on_focus_changed<R: Runtime>(app: &AppHandle<R>, focused: bool) {
    if let Some(core) = app.try_state::<AppCore>() {
        core.window_focus_changed(focused);
    }
}

/// Configures `builder` exactly as the production app is: plugins, set-up (the core is opened
/// there), window events and the command handler, then builds it with `context`. Generic over
/// the runtime so the IPC tests run the same configuration on Tauri's mock runtime.
///
/// # Errors
///
/// Returns the Tauri build error.
pub fn build_app<R: Runtime>(
    builder: tauri::Builder<R>,
    context: tauri::Context<R>,
    startup: startup::Startup,
    overrides: Overrides,
) -> tauri::Result<tauri::App<R>> {
    let state = std::cell::Cell::new(Some((startup, overrides)));
    builder
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let (startup, mut overrides) = state.take().ok_or("the app was set up twice")?;
            let exit = overrides.exit.take().unwrap_or_else(|| {
                let handle = app.handle().clone();
                Arc::new(move |code| handle.exit(code))
            });
            app.manage(AppExit(exit));
            let config = build_config(app.handle(), startup, overrides)
                .unwrap_or_else(|e| refuse_to_start(&e.to_string()));
            let data_dir = config.data_dir.clone();
            let data = switchyard_platform::paths::DataDir::resolve(Some(data_dir.clone()))
                .unwrap_or_else(|e| refuse_to_start(&e.to_string()));
            if data.create_all().is_ok() {
                install_logging(&data.log_dir());
            }
            let core = match tauri::async_runtime::block_on(AppCore::open(config)) {
                Ok(core) => core,
                Err(e) if e.message.contains("another Switchyard instance") => {
                    // A second instance would corrupt the first one's live cards: say so and
                    // exit. (Focusing the first window needs single-instance IPC; not yet.)
                    eprintln!("Switchyard is already running on this data directory.");
                    tracing::warn!("a second instance was refused");
                    std::process::exit(1);
                }
                // Returning the error would make Tauri panic with a backtrace: say what is wrong
                // in one line instead. The message holds no prompt or terminal content.
                Err(e) => refuse_to_start(&format!(
                    "the data directory {} cannot be used ({:?}: {})",
                    data_dir.display(),
                    e.code,
                    e.message
                )),
            };
            app.manage(core);
            tracing::info!("switchyard started");
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                request_quit(window.app_handle());
            }
            WindowEvent::Focused(focused) => on_focus_changed(window.app_handle(), *focused),
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_snapshot,
            commands::app_quit,
            commands::dialog_pick_directory,
            commands::boards_list,
            commands::board_get,
            commands::board_create,
            commands::board_rename,
            commands::board_reorder,
            commands::board_archive,
            commands::board_unarchive,
            commands::column_create,
            commands::column_rename,
            commands::column_reorder,
            commands::column_archive,
            commands::column_unarchive,
            commands::card_get,
            commands::card_create,
            commands::card_update,
            commands::card_set_directories,
            commands::card_move,
            commands::card_archive,
            commands::card_unarchive,
            commands::card_delete,
            commands::card_set_tags,
            commands::card_set_color,
            commands::cards_search,
            commands::tags_list,
            commands::tag_create,
            commands::tag_update,
            commands::tag_delete,
            commands::views_list,
            commands::view_cards,
            commands::view_create,
            commands::view_update,
            commands::view_reorder,
            commands::view_delete,
            commands::agents_list,
            commands::session_start,
            commands::session_resume,
            commands::session_stop,
            commands::session_write,
            commands::session_resize,
            commands::session_metadata,
            commands::session_history,
            commands::terminal_attach,
            commands::terminal_detach,
            commands::terminal_ack,
            commands::directory_inspect,
            commands::worktree_list,
            commands::worktree_status,
            commands::worktree_create,
            commands::worktree_remove,
            commands::costs_totals,
            commands::settings_get,
            commands::settings_update,
        ])
        .build(context)
}

/// The Tauri context of this app (`tauri.conf.json`, the capabilities, the assets). Generated
/// once, here, because every expansion embeds the macOS `Info.plist` and a second one in a test
/// binary would be a duplicate symbol at link time.
pub fn context<R: Runtime>() -> tauri::Context<R> {
    tauri::generate_context!()
}

/// Builds and runs the Tauri application.
///
/// # Panics
///
/// Panics if the Tauri runtime fails to start.
pub fn run() {
    // A refused start is decided before any window exists.
    let startup = match startup_from_env(|key| std::env::var_os(key)) {
        Ok(startup) => startup,
        Err(refused) => {
            eprintln!("switchyard: {}", refused.0);
            std::process::exit(EXIT_REFUSED);
        }
    };
    let app = build_app(
        tauri::Builder::default(),
        context(),
        startup,
        Overrides::default(),
    )
    .expect("error while building Switchyard");

    app.run(on_run_event);
}

/// The run-loop callback: Cmd-Q and the last window closing go through the quit flow. `code` is
/// `Some` when the exit was asked for by the app itself (after the flow), which must go
/// through.
pub fn on_run_event<R: Runtime>(handle: &AppHandle<R>, event: RunEvent) {
    if let RunEvent::ExitRequested { api, code, .. } = event
        && code.is_none()
    {
        api.prevent_exit();
        request_quit(handle);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn harness_runs() {
        assert_eq!(env!("CARGO_PKG_NAME"), "switchyard");
    }
}
