//! The network adapter: a fixed pool of HTTP worker threads.
//!
//! Workers fetch *and* ingest, so parsing and HTML conversion stay off the UI
//! thread; the UI receives finished [`FetchResponse`]s. Every channel is
//! bounded by [`FETCH_INFLIGHT_MAX`], which the engine never exceeds.

use buffer_engine::{FetchError, FetchRequest, FetchResponse, Fetcher};
use buffer_ingest::{FetchedFeed, IngestError};
use buffer_model::{
    Bounded, ERROR_BYTES_MAX, FEED_BYTES_MAX, FETCH_INFLIGHT_MAX, FETCH_REDIRECTS_MAX,
    FETCH_TIMEOUT,
};
use ureq::ResponseExt as _;

const USER_AGENT: &str =
    concat!("Buffer/", env!("CARGO_PKG_VERSION"), " (+https://github.com/mw2000/buffer)");

/// [`Fetcher`] over real HTTP.
#[derive(Debug)]
pub struct HttpFetcher {
    requests: flume::Sender<FetchRequest>,
    responses: flume::Receiver<FetchResponse>,
}

impl HttpFetcher {
    /// Starts the workers. `wake` receives a signal whenever a response is
    /// ready, so the UI can pump without polling.
    ///
    /// # Errors
    ///
    /// Fails if a worker thread cannot start.
    pub fn start(wake: &flume::Sender<()>) -> std::io::Result<Self> {
        let (requests, request_queue) = flume::bounded::<FetchRequest>(FETCH_INFLIGHT_MAX);
        let (response_queue, responses) = flume::bounded::<FetchResponse>(FETCH_INFLIGHT_MAX);
        let agent = Self::agent();
        for index in 0..FETCH_INFLIGHT_MAX {
            let worker = Worker {
                agent: agent.clone(),
                requests: request_queue.clone(),
                responses: response_queue.clone(),
                wake: wake.clone(),
            };
            std::thread::Builder::new()
                .name(format!("fetch-{index}"))
                .spawn(move || worker.run())?;
        }
        Ok(Self { requests, responses })
    }
}

impl Fetcher for HttpFetcher {
    fn submit(&mut self, request: FetchRequest) {
        // The channel holds FETCH_INFLIGHT_MAX requests and the engine never
        // has more outstanding, so this cannot be full.
        self.requests.try_send(request).expect("fetch queue sized to the in-flight limit");
    }

    fn poll(&mut self) -> Option<FetchResponse> {
        self.responses.try_recv().ok()
    }
}

/// A fetch thread: takes requests, fetches and ingests, and answers.
#[derive(Debug)]
pub struct Worker {
    agent: ureq::Agent,
    requests: flume::Receiver<FetchRequest>,
    responses: flume::Sender<FetchResponse>,
    wake: flume::Sender<()>,
}

impl Worker {
    fn run(self) {
        for request in &self.requests {
            let result = Self::fetch(&self.agent, &request);
            let response = FetchResponse { id: request.id, result };
            if self.responses.send(response).is_err() {
                return; // The app is shutting down.
            }
            let _ = self.wake.try_send(()); // A pending wake-up already suffices.
        }
    }
}

impl HttpFetcher {
    /// The HTTP agent for feeds and images: Buffer's user agent, and the fetch
    /// timeout and redirect limits.
    #[must_use]
    pub fn agent() -> ureq::Agent {
        ureq::Agent::config_builder()
            .timeout_global(Some(FETCH_TIMEOUT))
            .max_redirects(FETCH_REDIRECTS_MAX)
            .user_agent(USER_AGENT)
            .build()
            .into()
    }
}

impl Worker {
    #[tracing::instrument(
    name = "fetch",
    level = "info",
    skip_all,
    fields(url = %request.url, source = request.source.0),
)]
    fn fetch(agent: &ureq::Agent, request: &FetchRequest) -> Result<FetchedFeed, FetchError> {
        let limit = u64::try_from(FEED_BYTES_MAX).unwrap_or(u64::MAX);
        let mut response = agent.get(&request.url).call().map_err(Self::fetch_error)?;
        let served_from = response.get_uri().to_string();
        let body = response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .map_err(Self::fetch_error)?;
        let feed = FetchedFeed::ingest(&request.kind, &served_from, &body)?;
        tracing::info!(bytes = body.len(), entries = feed.entries.len(), "fetched");
        Ok(feed)
    }

    fn fetch_error(error: ureq::Error) -> FetchError {
        match error {
            ureq::Error::StatusCode(status) => FetchError::Status(status),
            ureq::Error::Timeout(_) => FetchError::Timeout,
            ureq::Error::BodyExceedsLimit(bytes) => {
                let bytes = usize::try_from(bytes).unwrap_or(usize::MAX);
                FetchError::Ingest(IngestError::TooLarge { bytes })
            }
            other => FetchError::Network(Bounded::clean_line(&other.to_string(), ERROR_BYTES_MAX)),
        }
    }
}
