//! `AppCore` (`commands.md` section 5). SKELETON: nothing can construct one yet.

use switchyard_model::CoreError;

use crate::config::AppCoreConfig;

#[cfg(feature = "test-clock")]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeliveryCounts {
    pub processed: u64,
    pub rejected: u64,
}

pub struct AppCore {
    _private: (),
}

impl AppCore {
    /// STUB: always returns `internal` "not implemented". The real one opens the database,
    /// starts the hook server, probes agents and restores every card.
    pub async fn open(_config: AppCoreConfig) -> Result<AppCore, CoreError> {
        Err(CoreError::not_implemented("AppCore::open"))
    }

    /// STUB: reports "no live session, exit now", which is true of the empty skeleton.
    pub async fn request_quit(&self) -> bool {
        true
    }

    /// STUB: ignores the change.
    pub fn window_focus_changed(&self, _focused: bool) {}

    /// STUB: drops the core.
    #[cfg(feature = "test-clock")]
    pub async fn crash_for_test(self) {}

    /// STUB: always zero.
    #[cfg(feature = "test-clock")]
    pub fn delivery_counts_for_test(&self, _card_id: &str) -> DeliveryCounts {
        DeliveryCounts::default()
    }
}
