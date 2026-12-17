//! The simulated clock and network.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use buffer_engine::{FetchRequest, FetchResponse, Fetcher, RequestId};
use buffer_ingest::FetchedFeed;
use buffer_model::{Clock, FETCH_INFLIGHT_MAX, Prng, Timestamp};

use crate::SimWeb;

/// A clock that only moves when the simulator says so.
#[derive(Clone, Debug)]
pub struct SimClock(Rc<Cell<Timestamp>>);

impl SimClock {
    /// A clock stopped at `start`.
    #[must_use]
    pub fn new(start: Timestamp) -> Self {
        Self(Rc::new(Cell::new(start)))
    }

    /// Moves time forward.
    pub fn advance(&self, millis: u64) {
        self.0.set(Timestamp(self.0.get().0 + millis));
    }
}

impl Clock for SimClock {
    fn now(&self) -> Timestamp {
        self.0.get()
    }
}

/// Delivers responses from the [`SimWeb`] after a simulated latency, in
/// latency order rather than submission order.
#[derive(Debug)]
pub struct SimNetwork {
    clock: SimClock,
    web: SimWeb,
    rng: Prng,
    /// Responses in flight, keyed by delivery time, then submission order.
    pending: BTreeMap<(Timestamp, u64), FetchResponse>,
    submitted: u64,
    delivered: u64,
}

impl SimNetwork {
    /// A network over `web` that reads `clock` for delivery times.
    #[must_use]
    pub fn new(clock: SimClock, web: SimWeb, seed: u64) -> Self {
        Self {
            clock,
            web,
            rng: Prng::new(seed),
            pending: BTreeMap::new(),
            submitted: 0,
            delivered: 0,
        }
    }

    /// The web behind the network, to turn its faults off.
    pub fn web_mut(&mut self) -> &mut SimWeb {
        &mut self.web
    }

    /// The process died; responses in flight die with it.
    pub fn crash(&mut self) {
        self.pending.clear();
    }

    /// Requests submitted and responses delivered over the network's lifetime.
    #[must_use]
    pub fn counts(&self) -> (u64, u64) {
        (self.submitted, self.delivered)
    }

    /// Responses not yet delivered.
    #[must_use]
    pub fn inflight(&self) -> usize {
        self.pending.len()
    }

    /// Checks that no request is answered twice.
    fn assert_unique(&self, id: RequestId) {
        assert!(
            self.pending.values().all(|response| response.id != id),
            "request {id:?} submitted twice"
        );
    }
}

impl Fetcher for SimNetwork {
    fn submit(&mut self, request: FetchRequest) {
        assert!(self.pending.len() < FETCH_INFLIGHT_MAX, "engine exceeded the fetch limit");
        self.assert_unique(request.id);
        let now = self.clock.now();
        let (latency, page) = self.web.get(&request.url, now, &mut self.rng);
        assert!(latency <= buffer_model::FETCH_TIMEOUT, "fetcher contract: bounded latency");
        let result = page.and_then(|page| {
            Ok(FetchedFeed::ingest(&request.kind, &page.served_from, &page.body)?)
        });
        if let Ok(feed) = &result {
            for entry in &feed.entries {
                entry.article.assert_valid();
            }
        }
        self.pending
            .insert((now.plus(latency), self.submitted), FetchResponse { id: request.id, result });
        self.submitted += 1;
    }

    fn poll(&mut self) -> Option<FetchResponse> {
        let now = self.clock.now();
        let (&key, _) = self.pending.first_key_value().filter(|((due, _), _)| *due <= now)?;
        self.delivered += 1;
        self.pending.remove(&key)
    }
}
