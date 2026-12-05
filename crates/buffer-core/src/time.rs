//! Time as an injected value, never read from the system inside the core.

use core::time::Duration;

use serde::{Deserialize, Serialize};

/// Milliseconds since the Unix epoch.
///
/// The core never calls `SystemTime::now()`; callers pass a `Timestamp` taken
/// from their [`Clock`], so a simulator can control time exactly.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Timestamp(pub u64);

impl Timestamp {
    /// The epoch itself.
    pub const ZERO: Self = Self(0);

    /// Returns `self + duration`, saturating at the far future.
    #[must_use]
    pub fn plus(self, duration: Duration) -> Self {
        let millis = u64::try_from(duration.as_millis()).unwrap_or(u64::MAX);
        Self(self.0.saturating_add(millis))
    }

    /// Returns the time elapsed since `earlier`, or zero if `earlier` is later.
    #[must_use]
    pub fn since(self, earlier: Self) -> Duration {
        Duration::from_millis(self.0.saturating_sub(earlier.0))
    }

    /// Converts signed epoch milliseconds, rejecting dates before 1970.
    #[must_use]
    pub fn from_epoch_millis(millis: i64) -> Option<Self> {
        u64::try_from(millis).ok().map(Self)
    }

    /// Whole seconds since the epoch.
    #[must_use]
    pub fn as_secs(self) -> u64 {
        self.0 / 1000
    }
}

/// A source of the current time.
pub trait Clock {
    /// The current time. Must never go backwards.
    fn now(&self) -> Timestamp;
}
