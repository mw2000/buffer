//! When to fetch what.
//!
//! Healthy sources refresh on their kind's interval; failing sources back off
//! exponentially up to [`BACKOFF_MAX`]. Small random jitter keeps a library
//! of feeds from refreshing in lockstep. At most [`FETCH_INFLIGHT_MAX`]
//! fetches run at once.

use core::time::Duration;
use std::collections::BTreeMap;

use crate::library::{Library, SourceId};
use crate::limits::{BACKOFF_BASE, BACKOFF_MAX, FETCH_FAILURES_MAX, FETCH_INFLIGHT_MAX};
use crate::prng::Prng;
use crate::time::Timestamp;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Slot {
    due: Timestamp,
    failures: u32,
    inflight: bool,
}

/// Fetch timing for every source. Not persisted: on launch, sources fetched
/// within their interval wait out the rest of it, the others refresh at once.
#[derive(Clone, Debug, Default)]
pub struct Scheduler {
    slots: BTreeMap<SourceId, Slot>,
}

impl Scheduler {
    /// Adds slots for new sources and drops slots of removed ones.
    pub fn sync(&mut self, library: &Library, now: Timestamp) {
        self.slots.retain(|id, _| library.source(*id).is_some());
        for source in library.sources() {
            self.slots.entry(source.id).or_insert_with(|| {
                let due = source.last_success.map_or(now, |last| {
                    last.plus(source.kind.refresh_interval())
                        .min(now.plus(source.kind.refresh_interval()))
                });
                Slot { due, failures: 0, inflight: false }
            });
        }
        assert_eq!(self.slots.len(), library.source_count());
    }

    /// Up to `capacity` sources due for a fetch, oldest due first, marked in
    /// flight.
    pub fn take_due(&mut self, now: Timestamp, capacity: usize) -> Vec<SourceId> {
        assert!(capacity <= FETCH_INFLIGHT_MAX);
        let mut due: Vec<(Timestamp, SourceId)> = self
            .slots
            .iter()
            .filter(|(_, slot)| !slot.inflight && slot.due <= now)
            .map(|(id, slot)| (slot.due, *id))
            .collect();
        due.sort_unstable();
        due.truncate(capacity);
        for (_, id) in &due {
            self.slots.get_mut(id).expect("due slot exists").inflight = true;
        }
        assert!(self.inflight_count() <= FETCH_INFLIGHT_MAX);
        due.into_iter().map(|(_, id)| id).collect()
    }

    /// Records a successful fetch.
    pub fn succeeded(&mut self, id: SourceId, now: Timestamp, interval: Duration, rng: &mut Prng) {
        let Some(slot) = self.slots.get_mut(&id) else { return };
        assert!(slot.inflight, "completion for a source that was not being fetched");
        slot.inflight = false;
        slot.failures = 0;
        slot.due = now.plus(interval).plus(jitter(interval, rng));
    }

    /// Records a failed fetch and backs off.
    pub fn failed(&mut self, id: SourceId, now: Timestamp, rng: &mut Prng) {
        let Some(slot) = self.slots.get_mut(&id) else { return };
        assert!(slot.inflight, "completion for a source that was not being fetched");
        slot.inflight = false;
        slot.failures = (slot.failures + 1).min(FETCH_FAILURES_MAX);
        let delay = backoff(slot.failures);
        slot.due = now.plus(delay).plus(jitter(delay, rng));
    }

    /// Records a fetch that should be retried immediately (a feed was
    /// discovered at another URL).
    pub fn retry_now(&mut self, id: SourceId, now: Timestamp) {
        let Some(slot) = self.slots.get_mut(&id) else { return };
        assert!(slot.inflight, "completion for a source that was not being fetched");
        slot.inflight = false;
        slot.due = now;
    }

    /// Makes one source, or all, due now. Fetches in flight are unaffected.
    pub fn refresh_now(&mut self, scope: Option<SourceId>, now: Timestamp) {
        for (id, slot) in &mut self.slots {
            if scope.is_none_or(|scope| scope == *id) {
                slot.due = slot.due.min(now);
                slot.failures = 0;
            }
        }
    }

    /// The earliest time a fetch will be due, if any source is idle.
    #[must_use]
    pub fn next_due(&self) -> Option<Timestamp> {
        self.slots.values().filter(|slot| !slot.inflight).map(|slot| slot.due).min()
    }

    /// Number of fetches in flight.
    #[must_use]
    pub fn inflight_count(&self) -> usize {
        self.slots.values().filter(|slot| slot.inflight).count()
    }

    /// Whether this source is being fetched.
    #[must_use]
    pub fn is_inflight(&self, id: SourceId) -> bool {
        self.slots.get(&id).is_some_and(|slot| slot.inflight)
    }

    /// Consecutive failures of a source.
    #[must_use]
    pub fn failures(&self, id: SourceId) -> u32 {
        self.slots.get(&id).map_or(0, |slot| slot.failures)
    }
}

/// `BACKOFF_BASE * 2^(failures - 1)`, capped at [`BACKOFF_MAX`].
fn backoff(failures: u32) -> Duration {
    assert!((1..=FETCH_FAILURES_MAX).contains(&failures));
    let factor = 1_u32 << (failures - 1);
    BACKOFF_BASE.saturating_mul(factor).min(BACKOFF_MAX)
}

/// Up to a tenth of `delay`, at least one millisecond of range.
fn jitter(delay: Duration, rng: &mut Prng) -> Duration {
    let max = u64::try_from(delay.as_millis() / 10).unwrap_or(u64::MAX).max(1);
    Duration::from_millis(rng.range(0..max))
}
