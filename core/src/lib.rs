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
pub mod quit;
pub mod startup;

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use switchyard_app::{
    AppCore, AppCoreConfig, ClockSource, Dialogs, GitHubOps, SystemNotifier, logging::RotatingLog,
};
use tauri::menu::{AboutMetadata, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Manager, RunEvent, Runtime, WindowEvent};

use quit::{QuitDecision, QuitGate, QuitRequest};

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
    /// Instead of the `gh` runner (`commands.md` section 4.12). Under the test-mode policy, `None`
    /// means GitHub is unavailable.
    pub github: Option<Arc<dyn GitHubOps>>,
    /// Instead of `AppHandle::exit` (the mock runtime has no way to exit).
    pub exit: Option<Arc<dyn Fn(i32) + Send + Sync>>,
    /// Do not install the application menu. The mock runtime's loop runs off the main thread, and
    /// on macOS the menu objects can only be created on the main thread. Tests call
    /// [`on_menu_event`] directly instead.
    pub no_menu: bool,
}

/// How the app ends the process once the quit flow has decided to: `AppHandle::exit`, or a test
/// double. Managed state, read by `app_quit` and the window-close path.
pub struct AppExit {
    exit: Arc<dyn Fn(i32) + Send + Sync>,
    gate: Arc<QuitGate>,
}

impl AppExit {
    /// Marks the exit as the app's own (so the run-loop callback lets it through), then exits.
    pub fn exit(&self, code: i32) {
        self.gate.begin_exit();
        (self.exit)(code);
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
    let test_mode = matches!(startup.policy, switchyard_app::AgentPolicy::TestOnly { .. });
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
        dialogs: overrides.dialogs.unwrap_or_else(|| {
            Arc::new(TauriDialogs {
                app: app.clone(),
                test_mode,
            })
        }),
        github: overrides.github,
    })
}

/// Every user-initiated quit (the Quit menu item, the window's close button, a framework exit
/// request) is decided here (`commands.md` section 4.1): with no live session the app exits;
/// otherwise it stays open, shows its window, and the core asks the UI (`sy:quit-requested`),
/// which answers with `app_quit`. Returns the decision, so the run-loop callback knows whether
/// to prevent the framework's exit.
fn route_quit<R: Runtime>(app: &AppHandle<R>, request: QuitRequest) -> QuitDecision {
    let live = app
        .try_state::<AppCore>()
        .map_or(0, |core| core.live_session_count());
    let decision = app.state::<Arc<QuitGate>>().decide(request, live);
    match decision {
        QuitDecision::Allow => {
            // The framework's own exit proceeds by itself; the others exit explicitly.
            if request == QuitRequest::User {
                app.state::<AppExit>().exit(0);
            }
        }
        QuitDecision::Ask => ask_to_quit(app),
        QuitDecision::Ignore => {}
    }
    decision
}

fn ask_to_quit<R: Runtime>(app: &AppHandle<R>) {
    show_main_window(app);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let core = app.state::<AppCore>();
        // The last session may have ended since the decision: then there is nothing to ask.
        if core.request_quit().await {
            app.state::<AppExit>().exit(0);
        }
    });
}

/// The start-up scene's `start` list (`commands.md` section 5): once the core is open, starts each
/// card in order at 100 x 30. A failure is logged (the error code only, never content) and the
/// next card is started.
fn spawn_scene_start<R: Runtime>(app: &AppHandle<R>, scene: startup::Scene) {
    if scene.start.is_empty() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let core = app.state::<AppCore>();
        for card_id in scene.start {
            let req = switchyard_model::SessionStartRequest {
                card_id,
                cols: 100,
                rows: 30,
            };
            if let Err(e) = core.session_start(req).await {
                tracing::warn!(code = ?e.code, "the start-up scene could not start a card");
            }
        }
    });
}

/// SIGTERM is a clean quit (`commands.md` section 5): the same as the Dock's Quit, with no
/// question. `AppExit::exit(0)` ends the run loop, and `RunEvent::Exit` ([`on_exit`]) stops every
/// live session. A second SIGTERM while that runs is received and dropped.
fn spawn_sigterm_listener<R: Runtime>(app: &AppHandle<R>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut term = match switchyard_platform::signals::Terminate::register() {
            Ok(term) => term,
            Err(e) => {
                tracing::warn!(error = %e, "SIGTERM is not handled");
                return;
            }
        };
        term.recv().await;
        tracing::info!("SIGTERM received, quitting");
        app.state::<AppExit>().exit(0);
        loop {
            term.recv().await;
        }
    });
}

/// Brings the window back if it is minimised or hidden, so the dialog can be seen.
fn show_main_window<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// The window close and Cmd-Q path: see [`route_quit`].
pub fn request_quit<R: Runtime>(app: &AppHandle<R>) {
    route_quit(app, QuitRequest::User);
}

/// Id of the Quit menu item that replaces the predefined one.
pub const QUIT_MENU_ID: &str = "switchyard-quit";

/// Tauri's default application menu, except that the predefined Quit item (which calls
/// `NSApplication terminate:` and so never reaches the run-loop callback) is a custom item with
/// the same label and accelerator whose handler is [`on_menu_event`].
///
/// # Errors
///
/// Returns the Tauri menu error.
pub fn app_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let name = app.package_info().name.clone();
    #[cfg(target_os = "macos")]
    let name_for_about = name.clone();
    let quit = MenuItem::with_id(
        app,
        QUIT_MENU_ID,
        format!("Quit {name}"),
        true,
        Some("CmdOrCtrl+Q"),
    )?;
    let window = Submenu::with_items(
        app,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
            #[cfg(target_os = "macos")]
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::close_window(app, None)?,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &PredefinedMenuItem::separator(app)?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;
    #[cfg(target_os = "macos")]
    {
        let application = Submenu::with_items(
            app,
            name,
            true,
            &[
                &PredefinedMenuItem::about(
                    app,
                    None,
                    Some(AboutMetadata {
                        name: Some(name_for_about),
                        version: Some(app.package_info().version.to_string()),
                        copyright: app.config().bundle.copyright.clone(),
                        authors: app.config().bundle.publisher.clone().map(|p| vec![p]),
                        ..Default::default()
                    }),
                )?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::services(app, None)?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::hide(app, None)?,
                &PredefinedMenuItem::hide_others(app, None)?,
                &PredefinedMenuItem::separator(app)?,
                &quit,
            ],
        )?;
        let view = Submenu::with_items(
            app,
            "View",
            true,
            &[&PredefinedMenuItem::fullscreen(app, None)?],
        )?;
        Menu::with_items(app, &[&application, &edit, &view, &window])
    }
    #[cfg(not(target_os = "macos"))]
    {
        let file = Submenu::with_items(app, "File", true, &[&quit])?;
        Menu::with_items(app, &[&file, &edit, &window])
    }
}

/// A menu item was chosen: Quit goes through the quit flow.
pub fn on_menu_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    if event.id().as_ref() == QUIT_MENU_ID {
        request_quit(app);
    }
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
    let with_menu = !overrides.no_menu;
    let state = std::cell::Cell::new(Some((startup, overrides)));
    let builder = if with_menu {
        builder.menu(app_menu)
    } else {
        builder
    };
    builder
        .on_menu_event(on_menu_event)
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let (startup, mut overrides) = state.take().ok_or("the app was set up twice")?;
            let exit = overrides.exit.take().unwrap_or_else(|| {
                let handle = app.handle().clone();
                Arc::new(move |code| handle.exit(code))
            });
            let gate = Arc::new(QuitGate::default());
            app.manage(gate.clone());
            app.manage(AppExit { exit, gate });
            let scene = startup.scene.clone();
            let test_mode = matches!(
                startup.policy,
                switchyard_app::AgentPolicy::TestOnly { .. });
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
            app.manage(scene.clone());
            spawn_scene_start(app.handle(), scene);
            spawn_sigterm_listener(app.handle());
            tracing::info!("switchyard started");
            if test_mode {
                tracing::info!(
                    "test mode is on: the agent is the fake CLI, no PATH lookup, claudePath limited to it"
                );
            }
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
            commands::dialog_pick_files,
            commands::url_open,
            commands::boards_list,
            commands::board_get,
            commands::board_create,
            commands::board_rename,
            commands::board_reorder,
            commands::board_archive,
            commands::board_unarchive,
            commands::board_repository_add,
            commands::board_repository_update,
            commands::board_repository_remove,
            commands::board_repository_reorder,
            commands::board_repository_set_primary,
            commands::board_set_claude_profile,
            commands::column_create,
            commands::column_rename,
            commands::column_reorder,
            commands::column_archive,
            commands::column_unarchive,
            commands::card_get,
            commands::card_create,
            commands::card_update,
            commands::card_set_repositories,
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
            commands::card_open_terminal,
            commands::costs_totals,
            commands::settings_get,
            commands::settings_update,
            commands::github_repositories_list,
            commands::github_labels_list,
            commands::github_milestones_list,
            commands::github_issues_list,
            commands::issues_import_options,
            commands::card_issue_open,
            commands::issues_import,
            commands::card_attachments_add,
            commands::card_attachment_remove,
            commands::card_attachment_preview,
            commands::claude_profiles_list,
            commands::claude_profile_create,
            commands::claude_profile_update,
            commands::claude_profile_delete,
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

/// The framework asks to exit (`RunEvent::ExitRequested`). Returns whether to prevent it. The
/// app's own exit after the quit flow (`AppExit::exit`, code `Some`) is let through; any other
/// request goes through the quit flow. On macOS the predefined Quit item and the Dock's Quit
/// never get here (`terminate:` skips `ExitRequested`, tao 0.38 `app_delegate.rs`); the custom
/// Quit item (`app_menu`) covers Cmd-Q, and this covers the framework's own requests.
pub fn on_exit_requested<R: Runtime>(handle: &AppHandle<R>, code: Option<i32>) -> bool {
    route_quit(handle, QuitRequest::ExitRequested { code }) != QuitDecision::Allow
}

/// Before the process ends by a path that could not be intercepted (the Dock's Quit, a log-out
/// or shutdown: macOS calls `terminate:`, tao has no `applicationShouldTerminate:`, so the run
/// loop only reports `RunEvent::Exit`), stops what is still live: SIGTERM to each process group,
/// SIGKILL after the grace, cards `ended` with `stopRequestedBy: appQuit`, all within the
/// contract's 6 s. After a confirmed quit nothing is live and this returns at once.
pub fn on_exit<R: Runtime>(handle: &AppHandle<R>) {
    if let Some(core) = handle.try_state::<AppCore>() {
        let _ = tauri::async_runtime::block_on(
            core.app_quit(switchyard_model::AppQuitRequest { confirmed: true }),
        );
    }
}

/// The run-loop callback: framework exit requests go through the quit flow, and the final
/// `Exit` stops any session still live.
pub fn on_run_event<R: Runtime>(handle: &AppHandle<R>, event: RunEvent) {
    match event {
        RunEvent::ExitRequested { api, code, .. } => {
            if on_exit_requested(handle, code) {
                api.prevent_exit();
            }
        }
        RunEvent::Exit => on_exit(handle),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn harness_runs() {
        assert_eq!(env!("CARGO_PKG_NAME"), "switchyard");
    }
}
