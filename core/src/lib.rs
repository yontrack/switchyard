//! Switchyard core: the Tauri application shell.

/// Builds and runs the Tauri application.
///
/// # Panics
///
/// Panics if the Tauri runtime fails to start.
pub fn run() {
    tauri::Builder::default()
        .run(tauri::generate_context!())
        .expect("error while running Switchyard");
}

#[cfg(test)]
mod tests {
    #[test]
    fn harness_runs() {
        assert_eq!(env!("CARGO_PKG_NAME"), "switchyard");
    }
}
