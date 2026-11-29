//! Clock source and the test clock (`commands.md` section 5).
//!
//! Every `at` the core gives the machine and the adapters, and every timer deadline, comes from
//! the [`ClockSource`]. The system clock is `SystemTime`; the test clock is the system time plus
//! an offset that [`TestClock::advance`] moves, so real pauses still behave as in production.

use std::time::{SystemTime, UNIX_EPOCH};

use switchyard_state::EpochMs;

#[cfg(feature = "test-clock")]
use std::future::Future;
#[cfg(feature = "test-clock")]
use std::pin::Pin;
#[cfg(feature = "test-clock")]
use std::sync::atomic::{AtomicI64, Ordering};
#[cfg(feature = "test-clock")]
use std::sync::{Arc, Mutex};

/// Where "now" comes from.
#[derive(Clone)]
pub enum ClockSource {
    System,
    #[cfg(feature = "test-clock")]
    Test(TestClock),
}

fn system_ms() -> EpochMs {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

impl ClockSource {
    /// Epoch milliseconds, UTC.
    pub fn now_ms(&self) -> EpochMs {
        match self {
            ClockSource::System => system_ms(),
            #[cfg(feature = "test-clock")]
            ClockSource::Test(clock) => clock.now_ms(),
        }
    }
}

#[cfg(feature = "test-clock")]
pub(crate) type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// What an `AppCore` offers to the test clock: one poll per live session, then the due timers.
#[cfg(feature = "test-clock")]
pub(crate) trait ClockDriver: Send + Sync {
    fn poll_all(&self) -> BoxFuture<'_, ()>;
    fn fire_due(&self) -> BoxFuture<'_, usize>;
}

#[cfg(feature = "test-clock")]
struct TestClockShared {
    offset_ms: AtomicI64,
    driver: Mutex<Option<std::sync::Arc<dyn ClockDriver>>>,
}

/// Shared offset added to the system time. Only the `test-clock` feature builds it.
#[cfg(feature = "test-clock")]
#[derive(Clone)]
pub struct TestClock {
    shared: Arc<TestClockShared>,
}

#[cfg(feature = "test-clock")]
impl Default for TestClock {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "test-clock")]
impl TestClock {
    /// Offset 0; the only constructor.
    pub fn new() -> TestClock {
        TestClock {
            shared: Arc::new(TestClockShared {
                offset_ms: AtomicI64::new(0),
                driver: Mutex::new(None),
            }),
        }
    }

    /// System time plus offset. Time keeps flowing.
    pub fn now_ms(&self) -> EpochMs {
        system_ms().saturating_add(self.shared.offset_ms.load(Ordering::SeqCst))
    }

    /// Moves the clock by `ms`, runs one poll per live session of the attached `AppCore` (in
    /// card ID order, after every input already queued for it), then fires every armed timer
    /// whose deadline has passed, ordered by (deadline, card ID, timer kind). Returns once
    /// every step has been persisted and its events enqueued, with the number of timers fired.
    pub async fn advance(&self, ms: u64) -> usize {
        let ms = i64::try_from(ms).unwrap_or(i64::MAX);
        self.shared.offset_ms.fetch_add(ms, Ordering::SeqCst);
        let driver = lock(&self.shared.driver).clone();
        match driver {
            Some(driver) => {
                driver.poll_all().await;
                driver.fire_due().await
            }
            None => 0,
        }
    }

    /// `AppCore::open` attaches its timer service here, replacing any earlier one.
    pub(crate) fn attach(&self, driver: Arc<dyn ClockDriver>) {
        *lock(&self.shared.driver) = Some(driver);
    }

    /// Detaches `driver` if it is still the attached one.
    pub(crate) fn detach(&self, driver: &Arc<dyn ClockDriver>) {
        let mut slot = lock(&self.shared.driver);
        if slot.as_ref().is_some_and(|d| Arc::ptr_eq(d, driver)) {
            *slot = None;
        }
    }
}

#[cfg(feature = "test-clock")]
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}
