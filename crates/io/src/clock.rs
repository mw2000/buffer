//! The wall clock, as the core's [`Clock`] port.

use core::cell::Cell;
use std::time::{SystemTime, UNIX_EPOCH};

use buffer_model::{Clock, Timestamp};

/// System time, clamped so it never goes backwards (the [`Clock`] contract)
/// even if the user or NTP moves the wall clock.
#[derive(Debug, Default)]
pub struct SystemClock {
    last: Cell<Timestamp>,
}

impl Clock for SystemClock {
    fn now(&self) -> Timestamp {
        let millis =
            SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis());
        let now = Timestamp(u64::try_from(millis).unwrap_or(u64::MAX)).max(self.last.get());
        self.last.set(now);
        now
    }
}

impl SystemClock {
    /// A seed for the engine's jitter, from the clock's sub-second noise.
    #[must_use]
    pub fn seed() -> u64 {
        let nanos =
            SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos());
        u64::try_from(nanos % u128::from(u64::MAX)).unwrap_or(0)
    }
}
