//! The IO-free engine: the live library, fetch scheduling, and fetches in
//! flight, driven by the caller's clock and [`Fetcher`].
//!
//! The engine performs no IO. Callers hand it the time, user commands, and a
//! [`Fetcher`]; it returns the [`Op`]s it applied, which the caller then
//! journals. The app drives it from the UI thread (every call is cheap,
//! bounded, in-memory work); the simulator drives it from a seeded loop.

mod metrics;
mod scheduler;

use std::collections::BTreeMap;

use buffer_ingest::{FetchedFeed, IngestError};
use buffer_library::{EntryId, FolderId, Library, Op, OpError, SourceId};
use buffer_model::limits::{FETCH_INFLIGHT_MAX, RESPONSES_PER_PUMP_MAX, SOURCES_MAX};
use buffer_model::prng::Prng;
use buffer_model::source::SourceKind;
use buffer_model::time::Timestamp;
use buffer_opml::OpmlFeed;
use serde::{Deserialize, Serialize};

use crate::metrics::metrics;
use crate::scheduler::Scheduler;

/// Identifies one fetch; unique for the engine's lifetime.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(pub u64);

/// A fetch for the [`Fetcher`] to perform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchRequest {
    /// Identifies the request; echoed in the response.
    pub id: RequestId,
    /// The source being fetched.
    pub source: SourceId,
    /// The source's kind, which tells [`buffer_ingest::ingest`] how to parse.
    pub kind: SourceKind,
    /// The URL to fetch.
    pub url: String,
}

/// The completion of a [`FetchRequest`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchResponse {
    /// The request this completes.
    pub id: RequestId,
    /// The ingested feed, or why there is none.
    pub result: Result<FetchedFeed, FetchError>,
}

/// Why a fetch produced no feed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, Serialize, Deserialize)]
pub enum FetchError {
    /// Connection, TLS, or DNS failure.
    #[error("network error: {0}")]
    Network(String),
    /// The fetch exceeded [`buffer_model::limits::FETCH_TIMEOUT`].
    #[error("timed out")]
    Timeout,
    /// The server answered with a non-success status.
    #[error("HTTP {0}")]
    Status(u16),
    /// The body did not ingest.
    #[error(transparent)]
    Ingest(#[from] IngestError),
}

/// The network port.
///
/// Contract: every submitted request eventually produces exactly one
/// response, within [`buffer_model::limits::FETCH_TIMEOUT`] of submission (real
/// time for the app, simulated time for the simulator). Responses may arrive
/// in any order. `submit` is never called with more than
/// [`FETCH_INFLIGHT_MAX`] requests outstanding.
pub trait Fetcher {
    /// Starts a fetch. Must not block.
    fn submit(&mut self, request: FetchRequest);
    /// Returns a completed fetch, if any. Must not block.
    fn poll(&mut self) -> Option<FetchResponse>;
}

/// Something the user asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Subscribe to one source, in a folder or at the top level, with an
    /// optional name of the user's.
    AddSource {
        /// What to subscribe to.
        kind: SourceKind,
        /// Where to put it.
        folder: Option<FolderId>,
        /// What to call it instead of the feed's title.
        name: Option<String>,
    },
    /// Subscribe to many (OPML import), creating their folders by name;
    /// feeds already followed are skipped.
    Import(Vec<OpmlFeed>),
    /// Unsubscribe.
    RemoveSource(SourceId),
    /// Rename a source; `None` goes back to the feed's title.
    RenameSource(SourceId, Option<String>),
    /// Move a source into a folder, or to the top level.
    MoveSource(SourceId, Option<FolderId>),
    /// Create a folder.
    AddFolder(String),
    /// Rename a folder.
    RenameFolder(FolderId, String),
    /// Delete a folder and the sources in it.
    RemoveFolder(FolderId),
    /// Mark one entry read or unread.
    SetRead(EntryId, bool),
    /// Star or unstar one entry.
    SetStarred(EntryId, bool),
    /// Mark the listed entries read: a timeline, or the part below the
    /// selection.
    MarkRead(Vec<EntryId>),
    /// Fetch a source, or everything, now.
    Refresh(Option<SourceId>),
}

impl Command {
    fn name(&self) -> &'static str {
        match self {
            Self::AddSource { .. } => "add_source",
            Self::Import(_) => "import",
            Self::RemoveSource(_) => "remove_source",
            Self::RenameSource(..) => "rename_source",
            Self::MoveSource(..) => "move_source",
            Self::AddFolder(_) => "add_folder",
            Self::RenameFolder(..) => "rename_folder",
            Self::RemoveFolder(_) => "remove_folder",
            Self::SetRead(..) => "set_read",
            Self::SetStarred(..) => "set_starred",
            Self::MarkRead(_) => "mark_read",
            Self::Refresh(_) => "refresh",
        }
    }
}

#[derive(Clone, Debug)]
struct Inflight {
    source: SourceId,
    kind: SourceKind,
}

/// How many times a source may be pointed at a discovered feed URL before
/// the discovery is treated as an error (guards against redirect loops).
const RELOCATIONS_MAX: u8 = 2;

/// The live reader state and its fetch loop.
#[derive(Debug)]
pub struct Engine {
    library: Library,
    scheduler: Scheduler,
    rng: Prng,
    inflight: BTreeMap<RequestId, Inflight>,
    relocations: BTreeMap<SourceId, u8>,
    next_request: u64,
}

impl Engine {
    /// Starts an engine on a recovered library.
    #[must_use]
    pub fn new(library: Library, seed: u64, now: Timestamp) -> Self {
        let mut scheduler = Scheduler::default();
        scheduler.sync(&library, now);
        Self {
            library,
            scheduler,
            rng: Prng::new(seed),
            inflight: BTreeMap::new(),
            relocations: BTreeMap::new(),
            next_request: 0,
        }
    }

    /// The live library.
    #[must_use]
    pub fn library(&self) -> &Library {
        &self.library
    }

    /// Whether a source is being fetched right now.
    #[must_use]
    pub fn is_fetching(&self, source: SourceId) -> bool {
        self.scheduler.is_inflight(source)
    }

    /// Number of fetches in flight.
    #[must_use]
    pub fn fetches_inflight(&self) -> usize {
        self.inflight.len()
    }

    /// When the engine next wants [`Engine::pump`] called, if it is idle.
    #[must_use]
    pub fn next_wakeup(&self) -> Option<Timestamp> {
        self.scheduler.next_due()
    }

    /// Performs a user command, returning the ops it applied.
    ///
    /// # Errors
    ///
    /// Returns the [`OpError`] of a rejected command, which changed nothing.
    #[tracing::instrument(
        name = "engine.command",
        level = "debug",
        skip_all,
        fields(command = command.name()),
    )]
    pub fn command(&mut self, command: Command, now: Timestamp) -> Result<Vec<Op>, OpError> {
        metrics().commands.add(1, &[opentelemetry::KeyValue::new("command", command.name())]);
        let ops = match command {
            Command::AddSource { kind, folder, name } => {
                vec![self.apply(Op::AddSource { kind, at: now, folder, name })?]
            }
            Command::Import(feeds) => self.import(feeds, now)?,
            Command::RemoveSource(source) => vec![self.apply(Op::RemoveSource { source })?],
            Command::RenameSource(source, name) => {
                vec![self.apply(Op::RenameSource { source, name })?]
            }
            Command::MoveSource(source, folder) => {
                vec![self.apply(Op::MoveSource { source, folder })?]
            }
            Command::AddFolder(name) => vec![self.apply(Op::AddFolder { name })?],
            Command::RenameFolder(folder, name) => {
                vec![self.apply(Op::RenameFolder { folder, name })?]
            }
            Command::RemoveFolder(folder) => vec![self.apply(Op::RemoveFolder { folder })?],
            Command::SetRead(entry, read) => vec![self.apply(Op::SetRead { entry, read })?],
            Command::SetStarred(entry, starred) => {
                vec![self.apply(Op::SetStarred { entry, starred })?]
            }
            Command::MarkRead(mut entries) => {
                // Journal only what changes; a long, mostly read timeline
                // would otherwise write every id it lists.
                entries.retain(|id| self.library.entry(*id).is_some_and(|entry| !entry.read));
                vec![self.apply(Op::MarkRead { entries })?]
            }
            Command::Refresh(scope) => {
                if scope.is_some_and(|id| self.library.source(id).is_none()) {
                    return Err(OpError::UnknownSource);
                }
                self.scheduler.refresh_now(scope, now);
                Vec::new()
            }
        };
        self.scheduler.sync(&self.library, now);
        Ok(ops)
    }

    /// Handles finished fetches and starts due ones. Returns the ops applied.
    pub fn pump(&mut self, fetcher: &mut impl Fetcher, now: Timestamp) -> Vec<Op> {
        let mut ops = Vec::new();
        for _ in 0..RESPONSES_PER_PUMP_MAX {
            let Some(response) = fetcher.poll() else { break };
            ops.extend(self.complete(response, now));
        }
        // Requests for since-removed sources still occupy the fetcher.
        let capacity = FETCH_INFLIGHT_MAX.saturating_sub(self.inflight.len());
        for source in self.scheduler.take_due(now, capacity) {
            let kind = self.library.source(source).expect("scheduled sources exist").kind.clone();
            let id = RequestId(self.next_request);
            self.next_request += 1;
            let url = kind.feed_url();
            tracing::debug!(?source, url, "fetch started");
            self.inflight.insert(id, Inflight { source, kind: kind.clone() });
            fetcher.submit(FetchRequest { id, source, kind, url });
        }
        assert!(self.inflight.len() <= FETCH_INFLIGHT_MAX);
        assert!(self.scheduler.inflight_count() <= self.inflight.len());
        ops
    }

    /// Adds every feed not yet followed, creating folders as needed. Stops
    /// at the first limit reached, keeping what was added before it.
    fn import(&mut self, feeds: Vec<OpmlFeed>, now: Timestamp) -> Result<Vec<Op>, OpError> {
        assert!(feeds.len() <= SOURCES_MAX);
        let mut ops = Vec::new();
        let mut failure = None;
        for feed in feeds {
            if self.library.find_source(&feed.kind).is_some() {
                continue;
            }
            // Every applied op goes into `ops`, even when a later one fails,
            // so the journal sees exactly what the library applied.
            if let Err(error) = self.import_one(feed, now, &mut ops) {
                failure = Some(error);
                break;
            }
        }
        match failure {
            Some(error) if ops.is_empty() => Err(error),
            _ if ops.is_empty() => Err(OpError::NoChange),
            _ => Ok(ops),
        }
    }

    fn import_one(
        &mut self,
        feed: OpmlFeed,
        now: Timestamp,
        ops: &mut Vec<Op>,
    ) -> Result<(), OpError> {
        let mut folder = None;
        if let Some(name) = &feed.folder {
            if self.library.find_folder(name).is_none() {
                ops.push(self.apply(Op::AddFolder { name: name.clone() })?);
            }
            folder = self.library.find_folder(name);
            assert!(folder.is_some(), "the folder exists or was just added");
        }
        let add = Op::AddSource { kind: feed.kind, at: now, folder, name: None };
        ops.push(self.apply(add)?);
        Ok(())
    }

    fn complete(&mut self, response: FetchResponse, now: Timestamp) -> Option<Op> {
        let inflight =
            self.inflight.remove(&response.id).expect("every response answers a request");
        let current = self.library.source(inflight.source).map(|source| &source.kind);
        if current != Some(&inflight.kind) {
            // Removed or relocated while in flight; the response is stale.
            self.scheduler.retry_now(inflight.source, now);
            return None;
        }
        let source = inflight.source;
        match response.result {
            Ok(feed) => {
                let (feed, unchanged) = self.library.diff_fetch(source, feed);
                let before = self.library.entry_count();
                let op = self.apply(Op::FetchSucceeded { source, at: now, feed, unchanged });
                let added = self.library.entry_count().saturating_sub(before);
                metrics().entries_added.add(u64::try_from(added).unwrap_or(0), &[]);
                record_fetch("ok");
                let interval = inflight.kind.refresh_interval();
                self.scheduler.succeeded(source, now, interval, &mut self.rng);
                Some(op.expect("a fetch for an existing source always applies"))
            }
            Err(FetchError::Ingest(IngestError::FeedLink { url })) => {
                Some(self.relocate(source, &url, now))
            }
            Err(error) => {
                record_fetch("error");
                tracing::info!(?source, %error, "fetch failed");
                self.scheduler.failed(source, now, &mut self.rng);
                let op = Op::FetchFailed { source, at: now, message: error.to_string() };
                Some(self.apply(op).expect("a failure for an existing source always applies"))
            }
        }
    }

    /// The source's URL served a page linking to a feed: follow it.
    fn relocate(&mut self, source: SourceId, url: &str, now: Timestamp) -> Op {
        let relocations = self.relocations.get(&source).copied().unwrap_or(0);
        let kind = url::Url::parse(url).ok().map(|url| SourceKind::from_feed_url(&url));
        let op = kind
            .filter(|_| relocations < RELOCATIONS_MAX)
            .map(|kind| Op::Relocate { source, kind });
        let applied = op.as_ref().map(|op| self.library.apply(op));
        if let (Some(op), Some(Ok(()))) = (op, &applied) {
            *self.relocations.entry(source).or_insert(0) += 1;
            record_fetch("relocated");
            self.scheduler.retry_now(source, now);
            return op;
        }
        record_fetch("error");
        self.scheduler.failed(source, now, &mut self.rng);
        let message = match applied {
            Some(Err(OpError::DuplicateSource(_))) => {
                "This site’s feed is already in your subscriptions.".to_owned()
            }
            _ => format!("The page links to a feed that could not be followed: {url}"),
        };
        let op = Op::FetchFailed { source, at: now, message };
        self.apply(op).expect("a failure for an existing source always applies")
    }

    fn apply(&mut self, op: Op) -> Result<Op, OpError> {
        self.library.apply(&op)?;
        Ok(op)
    }
}

fn record_fetch(outcome: &'static str) {
    metrics().fetches.add(1, &[opentelemetry::KeyValue::new("outcome", outcome)]);
}
