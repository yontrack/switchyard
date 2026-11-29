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

use std::sync::Arc;

use switchyard_app::{AppCore, AppCoreConfig, ClockSource, logging::RotatingLog};
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};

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

/// Builds the `AppCoreConfig` the app binary uses: `SWITCHYARD_DATA_DIR` or the per-user
/// directory, the relay next to the executable, the real environment, no PATH override, the
/// real home and managed-settings directories, the system clock.
fn build_config(
    app: &AppHandle,
    startup: startup::Startup,
) -> Result<AppCoreConfig, Box<dyn std::error::Error>> {
    let data = switchyard_platform::paths::DataDir::resolve(startup.data_dir)?;
    let exe = std::env::current_exe()?;
    Ok(AppCoreConfig {
        data_dir: data.root().to_path_buf(),
        relay_program: relay_program_next_to(&exe),
        parent_env: std::env::vars_os().collect(),
        path_override: None,
        home_dir: switchyard_platform::paths::home_dir()?,
        managed_settings_dir: switchyard_platform::paths::managed_settings_dir().ok(),
        agent_policy: startup.policy,
        clock: ClockSource::System,
        events: Arc::new(TauriEvents(app.clone())),
        notifier: Arc::new(TauriNotifier(app.clone())),
        dialogs: Arc::new(TauriDialogs(app.clone())),
    })
}

/// The window close and Cmd-Q path (`commands.md` section 4.1): with no live session the app
/// exits; otherwise the core asks the UI (`sy:quit-requested`) and the UI answers with
/// `app_quit`.
fn request_quit(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let core = app.state::<AppCore>();
        if core.request_quit().await {
            app.exit(0);
        }
    });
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
    let startup = std::cell::Cell::new(Some(startup));

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let startup = startup.take().ok_or("the app was set up twice")?;
            let config = build_config(app.handle(), startup)?;
            let data = switchyard_platform::paths::DataDir::resolve(Some(config.data_dir.clone()))?;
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
                Err(e) => return Err(format!("the core could not start ({:?})", e.code).into()),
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
            WindowEvent::Focused(focused) => {
                if let Some(core) = window.app_handle().try_state::<AppCore>() {
                    core.window_focus_changed(*focused);
                }
            }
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
        .build(tauri::generate_context!())
        .expect("error while building Switchyard");

    app.run(|handle, event| {
        // Cmd-Q and the last window closing: the quit flow decides. `code` is `Some` when the
        // exit was asked for by the app itself (after the flow), which must go through.
        if let RunEvent::ExitRequested { api, code, .. } = event
            && code.is_none()
        {
            api.prevent_exit();
            request_quit(handle);
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn harness_runs() {
        assert_eq!(env!("CARGO_PKG_NAME"), "switchyard");
    }
}
