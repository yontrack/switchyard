//! An idle-sleep assertion: while one is held the system does not sleep when idle; the display
//! still may (`Settings.keepAwake`, issue #11). macOS: `IOPMAssertionCreateWithName` with
//! `PreventUserIdleSystemSleep`. The system releases it if the process exits.

use crate::{PlatformError, Result};

/// A held assertion; dropping it releases it.
#[derive(Debug)]
pub struct AwakeAssertion {
    #[cfg(target_os = "macos")]
    id: u32,
}

#[cfg(target_os = "macos")]
mod iokit {
    use objc2_core_foundation::CFString;

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        pub fn IOPMAssertionCreateWithName(
            assertion_type: &CFString,
            level: u32,
            name: &CFString,
            id: *mut u32,
        ) -> i32;
        pub fn IOPMAssertionRelease(id: u32) -> i32;
    }

    /// `kIOPMAssertionLevelOn`.
    pub const LEVEL_ON: u32 = 255;
    /// `kIOPMAssertionTypePreventUserIdleSystemSleep`.
    pub const PREVENT_IDLE_SYSTEM_SLEEP: &str = "PreventUserIdleSystemSleep";
}

impl AwakeAssertion {
    /// Takes an assertion named `reason` (shown by `pmset -g assertions`).
    #[cfg(target_os = "macos")]
    pub fn hold(reason: &str) -> Result<AwakeAssertion> {
        use objc2_core_foundation::CFString;
        let kind = CFString::from_static_str(iokit::PREVENT_IDLE_SYSTEM_SLEEP);
        let name = CFString::from_str(reason);
        let mut id = 0u32;
        // SAFETY: both strings outlive the call and `id` is a valid out pointer.
        let rc =
            unsafe { iokit::IOPMAssertionCreateWithName(&kind, iokit::LEVEL_ON, &name, &mut id) };
        if rc == 0 {
            Ok(AwakeAssertion { id })
        } else {
            Err(PlatformError::Io(std::io::Error::other(
                "the power assertion was refused",
            )))
        }
    }

    /// Not built for other platforms yet: nothing is held.
    #[cfg(not(target_os = "macos"))]
    pub fn hold(_reason: &str) -> Result<AwakeAssertion> {
        Err(PlatformError::Io(std::io::Error::from(
            std::io::ErrorKind::Unsupported,
        )))
    }
}

impl Drop for AwakeAssertion {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        // SAFETY: `id` came from a successful create and is released once.
        unsafe {
            iokit::IOPMAssertionRelease(self.id);
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    fn assertions() -> String {
        let out = std::process::Command::new("/usr/bin/pmset")
            .args(["-g", "assertions"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// Takes a real assertion for a moment: run by hand only
    /// (`cargo test -p switchyard-platform power -- --ignored`).
    #[test]
    #[ignore = "holds a real power assertion; manual check of issue #11"]
    fn a_held_assertion_is_listed_by_pmset_and_gone_once_dropped() {
        let name = format!("Switchyard: manual check {}", std::process::id());
        let held = AwakeAssertion::hold(&name).unwrap();
        let listed = assertions();
        assert!(
            listed.contains(&name) && listed.contains("PreventUserIdleSystemSleep"),
            "{listed}"
        );
        drop(held);
        assert!(!assertions().contains(&name));
    }
}
