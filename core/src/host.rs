//! The Tauri implementations of the core's callback traits: events, desktop notifications and
//! the folder picker and the URL opener.

use std::path::PathBuf;

use switchyard_app::{CoreEvent, Dialogs, EventSink, SystemNotifier};
use tauri::{AppHandle, Emitter, Runtime};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_notification::NotificationExt;

/// Every event goes to all webviews (`events.md` section 1), under its `sy:` name, with the
/// event's own payload.
pub struct TauriEvents<R: Runtime>(pub AppHandle<R>);

impl<R: Runtime> EventSink for TauriEvents<R> {
    fn emit(&self, event: CoreEvent) {
        if self.0.emit(event.name(), &event).is_err() {
            // The webview is gone (shutting down): nothing to deliver to. Never log the payload.
            tracing::debug!(event = event.name(), "an event could not be delivered");
        }
    }
}

/// The notification plugin. `false` when the OS refuses (permission not granted).
pub struct TauriNotifier<R: Runtime>(pub AppHandle<R>);

impl<R: Runtime> SystemNotifier for TauriNotifier<R> {
    fn show(&self, title: &str, body: &str) -> bool {
        self.0
            .notification()
            .builder()
            .title(title)
            .body(body)
            .show()
            .is_ok()
    }
}

/// The dialog plugin's folder picker. Called from a blocking thread by the core.
pub struct TauriDialogs<R: Runtime>(pub AppHandle<R>);

impl<R: Runtime> Dialogs for TauriDialogs<R> {
    fn pick_directory(&self, title: Option<&str>) -> Option<PathBuf> {
        let mut dialog = self.0.dialog().file();
        if let Some(title) = title {
            dialog = dialog.set_title(title);
        }
        dialog
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
    }

    fn pick_files(&self, title: Option<&str>) -> Vec<PathBuf> {
        let mut dialog = self.0.dialog().file();
        if let Some(title) = title {
            dialog = dialog.set_title(title);
        }
        dialog
            .blocking_pick_files()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|p| p.into_path().ok())
            .collect()
    }

    /// The platform module's opener (`open` on macOS), not a Tauri plugin.
    fn open_url(&self, url: &str) -> bool {
        switchyard_platform::process::open_url(url).is_ok()
    }
}
