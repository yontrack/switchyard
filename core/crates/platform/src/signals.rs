//! Termination signals, so the app can treat SIGTERM as a clean quit (`commands.md` section 5).
//!
//! Unix only; other platforms have no such signal and [`Terminate::recv`] never completes.
//! SIGINT and SIGHUP are left alone.

use std::io;

/// A listener for SIGTERM. Registering it replaces the default action (dying at once) for the
/// life of the process, even after the listener is dropped.
pub struct Terminate {
    #[cfg(unix)]
    signal: tokio::signal::unix::Signal,
}

impl Terminate {
    /// Registers the handler. Must be called inside a tokio runtime.
    ///
    /// # Errors
    ///
    /// Returns the operating system's error.
    pub fn register() -> io::Result<Self> {
        #[cfg(unix)]
        {
            let signal = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
            Ok(Self { signal })
        }
        #[cfg(not(unix))]
        {
            Ok(Self {})
        }
    }

    /// Completes each time SIGTERM arrives (signals that arrive close together may coalesce).
    pub async fn recv(&mut self) {
        #[cfg(unix)]
        {
            self.signal.recv().await;
        }
        #[cfg(not(unix))]
        {
            std::future::pending::<()>().await;
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_sigterm_to_ourselves_is_received_and_does_not_kill_the_process() {
        let mut term = Terminate::register().unwrap();
        // SAFETY: raising a signal whose handler is registered above.
        assert_eq!(unsafe { libc::raise(libc::SIGTERM) }, 0);
        tokio::time::timeout(std::time::Duration::from_secs(10), term.recv())
            .await
            .expect("SIGTERM was not delivered");
    }
}
