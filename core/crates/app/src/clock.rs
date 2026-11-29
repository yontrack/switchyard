//! Clock source and the test clock (`commands.md` section 5).

#[cfg(feature = "test-clock")]
use std::sync::Arc;
#[cfg(feature = "test-clock")]
use std::sync::atomic::{AtomicI64, Ordering};
#[cfg(feature = "test-clock")]
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(feature = "test-clock")]
use switchyard_state::EpochMs;

pub enum ClockSource {
    System,
    #[cfg(feature = "test-clock")]
    Test(TestClock),
}

/// Shared offset added to the system time. Only the `test-clock` feature builds it.
#[cfg(feature = "test-clock")]
#[derive(Clone, Default)]
pub struct TestClock {
    offset_ms: Arc<AtomicI64>,
}

#[cfg(feature = "test-clock")]
impl TestClock {
    /// Offset 0; the only constructor.
    pub fn new() -> TestClock {
        TestClock::default()
    }

    /// System time plus offset. Real.
    pub fn now_ms(&self) -> EpochMs {
        let system = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        system.saturating_add(self.offset_ms.load(Ordering::SeqCst))
    }

    /// STUB: adds `ms` to the offset and nothing else. It does not poll sessions or fire timers
    /// (no timer service yet) and always returns 0.
    pub async fn advance(&self, ms: u64) -> usize {
        let ms = i64::try_from(ms).unwrap_or(i64::MAX);
        self.offset_ms.fetch_add(ms, Ordering::SeqCst);
        0
    }
}
