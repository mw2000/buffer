//! The library: sources, entries, and read/star state.
//!
//! The library changes only through [`Library::apply`], one [`Op`] at a time.
//! Ops are deterministic: applying the same sequence to an empty library
//! always yields an equal library. The journal persists exactly the ops that
//! applied successfully, and recovery replays them.

use core::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::article::Article;
use crate::ingest::{FetchedEntry, FetchedFeed, HnMeta};
use crate::limits::{
    ENTRIES_MAX, ENTRIES_PER_SOURCE_MAX, ERROR_BYTES_MAX, FEED_ITEMS_MAX, SOURCES_MAX,
    TITLE_BYTES_MAX,
};
use crate::source::{SourceGroup, SourceKind};
use crate::text::clean_line;
use crate::time::Timestamp;

/// Identifies a source for the lifetime of the library. Never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SourceId(pub u32);

/// Identifies an entry for the lifetime of the library. Never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EntryId(pub u64);

/// A subscribed source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    /// Stable identity.
    pub id: SourceId,
    /// What the source is and where to fetch it.
    pub kind: SourceKind,
    /// Display name.
    pub title: String,
    /// The website the feed belongs to.
    pub site_url: Option<String>,
    /// When the user added it.
    pub added_at: Timestamp,
    /// The last successful fetch.
    pub last_success: Option<Timestamp>,
    /// The last failure, cleared by the next success.
    pub last_failure: Option<FetchFailure>,
    /// Number of unread entries. Derived; rebuilt on load.
    #[serde(skip)]
    pub unread: u32,
}

/// A failed fetch, for display.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchFailure {
    /// When it failed.
    pub at: Timestamp,
    /// Short, human-readable reason.
    pub message: String,
}

/// One item from a source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Stable identity.
    pub id: EntryId,
    /// The source it came from.
    pub source: SourceId,
    /// Identity within the source, from the feed.
    pub guid: String,
    /// Plain-text title.
    pub title: String,
    /// Link to the item on the web.
    pub url: Option<String>,
    /// Author name.
    pub author: Option<String>,
    /// Publication time, never later than when it was first fetched.
    pub published: Timestamp,
    /// Last fetch that listed this entry.
    pub last_seen: Timestamp,
    /// One-line preview.
    pub summary: String,
    /// The converted body.
    pub article: Arc<Article>,
    /// Hacker News metadata.
    pub hn: Option<HnMeta>,
    /// Hash of the source data the entry was built from.
    pub content_hash: u64,
    /// Whether the user has read it.
    pub read: bool,
    /// Whether the user starred it.
    pub starred: bool,
}

/// A change to the library. The unit of journaling and replay.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    /// Subscribe to a source; it gets the next [`SourceId`].
    AddSource {
        /// What to subscribe to.
        kind: SourceKind,
        /// When.
        at: Timestamp,
    },
    /// Unsubscribe, deleting the source's entries.
    RemoveSource {
        /// Which source.
        source: SourceId,
    },
    /// Point a source at a different feed (discovered or reclassified).
    Relocate {
        /// Which source.
        source: SourceId,
        /// Its new kind.
        kind: SourceKind,
    },
    /// Merge a successful fetch.
    FetchSucceeded {
        /// Which source.
        source: SourceId,
        /// When the fetch completed.
        at: Timestamp,
        /// Feed metadata and the new or changed entries only.
        feed: FetchedFeed,
        /// Existing entries the fetch listed unchanged.
        unchanged: Vec<EntryId>,
    },
    /// Record a failed fetch.
    FetchFailed {
        /// Which source.
        source: SourceId,
        /// When the fetch failed.
        at: Timestamp,
        /// Short reason.
        message: String,
    },
    /// Mark one entry read or unread.
    SetRead {
        /// Which entry.
        entry: EntryId,
        /// New state.
        read: bool,
    },
    /// Star or unstar one entry.
    SetStarred {
        /// Which entry.
        entry: EntryId,
        /// New state.
        starred: bool,
    },
    /// Mark these entries read: a whole timeline, or part of one. Entries
    /// already read or since pruned are skipped.
    MarkRead {
        /// Which entries; at most [`ENTRIES_MAX`].
        entries: Vec<EntryId>,
    },
}

/// Why an op was not applied. Rejected ops change nothing and are not journaled.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OpError {
    /// The library already has [`SOURCES_MAX`] sources.
    #[error("you can follow at most {SOURCES_MAX} sources")]
    TooManySources,
    /// Another source already uses this feed URL.
    #[error("already subscribed to {0}")]
    DuplicateSource(String),
    /// The source does not exist (it may have been removed).
    #[error("unknown source")]
    UnknownSource,
    /// The entry does not exist (it may have been pruned).
    #[error("unknown entry")]
    UnknownEntry,
    /// The op would not change anything.
    #[error("nothing to change")]
    NoChange,
}

/// How far back the Today view reaches, as in `NetNewsWire`.
pub const TODAY_WINDOW: core::time::Duration = core::time::Duration::from_secs(24 * 60 * 60);

/// A filtered view of entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum View {
    /// Every entry.
    All,
    /// Unread entries.
    Unread,
    /// Starred entries.
    Starred,
    /// Entries published within [`TODAY_WINDOW`] of now.
    Today,
    /// Entries of every source in one sidebar folder.
    Group(SourceGroup),
    /// One source's entries.
    Source(SourceId),
}

/// All reader state that persists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Library {
    next_source_id: u32,
    next_entry_id: u64,
    sources: BTreeMap<SourceId, Source>,
    entries: BTreeMap<EntryId, Entry>,
    /// Per source, guid to entry. Derived; rebuilt on load.
    guids: BTreeMap<SourceId, BTreeMap<String, EntryId>>,
}

/// The serialised form of a [`Library`], without derived indexes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LibraryData {
    next_source_id: u32,
    next_entry_id: u64,
    sources: Vec<Source>,
    entries: Vec<Entry>,
}

impl Library {
    /// Applies one op, or rejects it without changing anything.
    ///
    /// # Errors
    ///
    /// Returns why the op was rejected.
    pub fn apply(&mut self, op: &Op) -> Result<(), OpError> {
        let result = match op {
            Op::AddSource { kind, at } => self.add_source(kind, *at),
            Op::RemoveSource { source } => self.remove_source(*source),
            Op::Relocate { source, kind } => self.relocate(*source, kind),
            Op::FetchSucceeded { source, at, feed, unchanged } => {
                self.fetch_succeeded(*source, *at, feed, unchanged)
            }
            Op::FetchFailed { source, at, message } => self.fetch_failed(*source, *at, message),
            Op::SetRead { entry, read } => self.set_read(*entry, *read),
            Op::SetStarred { entry, starred } => self.set_starred(*entry, *starred),
            Op::MarkRead { entries } => self.mark_read(entries),
        };
        if cfg!(debug_assertions) {
            self.assert_invariants();
        }
        result
    }

    /// The source with this id.
    #[must_use]
    pub fn source(&self, id: SourceId) -> Option<&Source> {
        self.sources.get(&id)
    }

    /// All sources, by id (that is, in the order they were added).
    pub fn sources(&self) -> impl Iterator<Item = &Source> {
        self.sources.values()
    }

    /// Number of sources.
    #[must_use]
    pub fn source_count(&self) -> usize {
        self.sources.len()
    }

    /// The entry with this id.
    #[must_use]
    pub fn entry(&self, id: EntryId) -> Option<&Entry> {
        self.entries.get(&id)
    }

    /// All entries, by id.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values()
    }

    /// Number of entries.
    #[must_use]
    pub fn entry_count(&self) -> usize {
        self.entries.len()
    }

    /// Unread entries across all sources.
    #[must_use]
    pub fn unread_total(&self) -> u32 {
        self.sources.values().map(|source| source.unread).sum()
    }

    /// Starred entries across all sources.
    #[must_use]
    pub fn starred_total(&self) -> usize {
        self.entries.values().filter(|entry| entry.starred).count()
    }

    /// The source already subscribed to `kind`'s feed, if any.
    #[must_use]
    pub fn find_source(&self, kind: &SourceKind) -> Option<SourceId> {
        let url = kind.feed_url();
        self.sources.values().find(|source| source.kind.feed_url() == url).map(|source| source.id)
    }

    /// Entries in `view` at time `now`, newest first; ties broken by id,
    /// newest first.
    #[must_use]
    pub fn entries_in(&self, view: View, now: Timestamp) -> Vec<EntryId> {
        let today = Timestamp(now.0.saturating_sub(window_millis()));
        let mut entries: Vec<&Entry> = match view {
            View::Source(source) => self
                .guids
                .get(&source)
                .into_iter()
                .flat_map(BTreeMap::values)
                .filter_map(|id| self.entries.get(id))
                .collect(),
            View::All => self.entries.values().collect(),
            View::Unread => self.entries.values().filter(|entry| !entry.read).collect(),
            View::Starred => self.entries.values().filter(|entry| entry.starred).collect(),
            View::Today => self.entries.values().filter(|entry| entry.published >= today).collect(),
            View::Group(group) => self
                .entries
                .values()
                .filter(|entry| self.sources[&entry.source].kind.group() == group)
                .collect(),
        };
        entries.sort_unstable_by_key(|entry| (Reverse(entry.published), Reverse(entry.id)));
        entries.into_iter().map(|entry| entry.id).collect()
    }

    /// Unread entries in `view` at time `now`.
    #[must_use]
    pub fn unread_in(&self, view: View, now: Timestamp) -> u32 {
        match view {
            View::All | View::Unread => self.unread_total(),
            View::Source(id) => self.sources.get(&id).map_or(0, |source| source.unread),
            View::Group(group) => self
                .sources
                .values()
                .filter(|source| source.kind.group() == group)
                .map(|source| source.unread)
                .sum(),
            View::Starred | View::Today => {
                let listed = self.entries_in(view, now);
                let unread =
                    listed.iter().filter_map(|id| self.entries.get(id)).filter(|e| !e.read);
                u32::try_from(unread.count()).expect("entries are bounded by ENTRIES_MAX")
            }
        }
    }

    /// Splits a fetch into what changed and what is already stored unchanged,
    /// so only the difference is journaled.
    #[must_use]
    pub fn diff_fetch(
        &self,
        source: SourceId,
        mut feed: FetchedFeed,
    ) -> (FetchedFeed, Vec<EntryId>) {
        let Some(guids) = self.guids.get(&source) else {
            return (feed, Vec::new());
        };
        let mut unchanged = Vec::new();
        feed.entries.retain(|fetched| {
            let stored = guids.get(&fetched.guid).and_then(|id| self.entries.get(id));
            match stored {
                Some(entry) if entry.content_hash == fetched.content_hash => {
                    unchanged.push(entry.id);
                    false
                }
                _ => true,
            }
        });
        (feed, unchanged)
    }

    fn add_source(&mut self, kind: &SourceKind, at: Timestamp) -> Result<(), OpError> {
        if self.sources.len() >= SOURCES_MAX {
            return Err(OpError::TooManySources);
        }
        if self.find_source(kind).is_some() {
            return Err(OpError::DuplicateSource(kind.default_title()));
        }
        let id = SourceId(self.next_source_id);
        self.next_source_id += 1;
        let source = Source {
            id,
            kind: kind.clone(),
            title: clean_line(&kind.default_title(), TITLE_BYTES_MAX),
            site_url: None,
            added_at: at,
            last_success: None,
            last_failure: None,
            unread: 0,
        };
        self.sources.insert(id, source);
        self.guids.insert(id, BTreeMap::new());
        Ok(())
    }

    fn remove_source(&mut self, id: SourceId) -> Result<(), OpError> {
        self.sources.remove(&id).ok_or(OpError::UnknownSource)?;
        let guids = self.guids.remove(&id).unwrap_or_default();
        for entry in guids.values() {
            self.entries.remove(entry);
        }
        Ok(())
    }

    fn relocate(&mut self, id: SourceId, kind: &SourceKind) -> Result<(), OpError> {
        let current = self.sources.get(&id).ok_or(OpError::UnknownSource)?;
        if current.kind == *kind {
            return Err(OpError::NoChange);
        }
        if self.find_source(kind).is_some_and(|other| other != id) {
            return Err(OpError::DuplicateSource(kind.default_title()));
        }
        let source = self.sources.get_mut(&id).ok_or(OpError::UnknownSource)?;
        source.kind = kind.clone();
        if let Some(title) = kind.fixed_title() {
            title.clone_into(&mut source.title);
        }
        Ok(())
    }

    fn fetch_succeeded(
        &mut self,
        id: SourceId,
        at: Timestamp,
        feed: &FetchedFeed,
        unchanged: &[EntryId],
    ) -> Result<(), OpError> {
        assert!(feed.entries.len() + unchanged.len() <= FEED_ITEMS_MAX);
        let source = self.sources.get_mut(&id).ok_or(OpError::UnknownSource)?;
        source.last_success = Some(at);
        source.last_failure = None;
        if let Some(title) = source.kind.fixed_title() {
            title.clone_into(&mut source.title);
        } else if let Some(title) = &feed.title {
            source.title = clean_line(title, TITLE_BYTES_MAX);
        }
        if feed.site_url.is_some() {
            source.site_url.clone_from(&feed.site_url);
        }
        if let SourceKind::Feed { url } = &source.kind
            && feed.is_substack
            && let Some(kind) = substack_kind(url)
        {
            source.kind = kind;
        }

        for entry_id in unchanged {
            if let Some(entry) = self.entries.get_mut(entry_id) {
                assert_eq!(entry.source, id, "unchanged entry from another source");
                entry.last_seen = at;
            }
        }
        for fetched in &feed.entries {
            self.merge_entry(id, at, fetched);
        }
        self.prune(id);
        Ok(())
    }

    fn merge_entry(&mut self, source_id: SourceId, at: Timestamp, fetched: &FetchedEntry) {
        let published = fetched.published.map_or(at, |published| published.min(at));
        let guids = self.guids.entry(source_id).or_default();
        if let Some(existing) = guids.get(&fetched.guid) {
            let entry = self.entries.get_mut(existing).expect("guid index points at an entry");
            entry.title.clone_from(&fetched.title);
            entry.url.clone_from(&fetched.url);
            entry.author.clone_from(&fetched.author);
            entry.published = published;
            entry.last_seen = at;
            entry.summary.clone_from(&fetched.summary);
            entry.article = Arc::clone(&fetched.article);
            entry.hn = fetched.hn;
            entry.content_hash = fetched.content_hash;
            return;
        }
        let id = EntryId(self.next_entry_id);
        self.next_entry_id += 1;
        guids.insert(fetched.guid.clone(), id);
        let entry = Entry {
            id,
            source: source_id,
            guid: fetched.guid.clone(),
            title: fetched.title.clone(),
            url: fetched.url.clone(),
            author: fetched.author.clone(),
            published,
            last_seen: at,
            summary: fetched.summary.clone(),
            article: Arc::clone(&fetched.article),
            hn: fetched.hn,
            content_hash: fetched.content_hash,
            read: false,
            starred: false,
        };
        self.entries.insert(id, entry);
        if let Some(source) = self.sources.get_mut(&source_id) {
            source.unread += 1;
        }
    }

    /// Keeps the newest [`ENTRIES_PER_SOURCE_MAX`] entries of a source,
    /// preferring starred entries, then those the feed still lists.
    fn prune(&mut self, source_id: SourceId) {
        let Some(guids) = self.guids.get_mut(&source_id) else { return };
        if guids.len() <= ENTRIES_PER_SOURCE_MAX {
            return;
        }
        let mut ranked: Vec<&Entry> =
            guids.values().filter_map(|id| self.entries.get(id)).collect();
        ranked.sort_unstable_by_key(|entry| {
            (
                Reverse(entry.starred),
                Reverse(entry.last_seen),
                Reverse(entry.published),
                Reverse(entry.id),
            )
        });
        let victims: Vec<(EntryId, String, bool)> = ranked[ENTRIES_PER_SOURCE_MAX..]
            .iter()
            .map(|entry| (entry.id, entry.guid.clone(), entry.read))
            .collect();
        for (id, guid, read) in victims {
            guids.remove(&guid);
            self.entries.remove(&id);
            if !read && let Some(source) = self.sources.get_mut(&source_id) {
                source.unread -= 1;
            }
        }
        assert_eq!(guids.len(), ENTRIES_PER_SOURCE_MAX);
    }

    fn fetch_failed(&mut self, id: SourceId, at: Timestamp, message: &str) -> Result<(), OpError> {
        let source = self.sources.get_mut(&id).ok_or(OpError::UnknownSource)?;
        source.last_failure =
            Some(FetchFailure { at, message: clean_line(message, ERROR_BYTES_MAX) });
        Ok(())
    }

    fn set_read(&mut self, id: EntryId, read: bool) -> Result<(), OpError> {
        let entry = self.entries.get_mut(&id).ok_or(OpError::UnknownEntry)?;
        if entry.read == read {
            return Err(OpError::NoChange);
        }
        entry.read = read;
        let source = self.sources.get_mut(&entry.source).expect("entry belongs to a source");
        if read {
            source.unread -= 1;
        } else {
            source.unread += 1;
        }
        Ok(())
    }

    fn set_starred(&mut self, id: EntryId, starred: bool) -> Result<(), OpError> {
        let entry = self.entries.get_mut(&id).ok_or(OpError::UnknownEntry)?;
        if entry.starred == starred {
            return Err(OpError::NoChange);
        }
        entry.starred = starred;
        Ok(())
    }

    fn mark_read(&mut self, ids: &[EntryId]) -> Result<(), OpError> {
        assert!(ids.len() <= ENTRIES_MAX, "a timeline never lists more than ENTRIES_MAX");
        let mut changed = false;
        for id in ids {
            let Some(entry) = self.entries.get_mut(id) else { continue };
            if entry.read {
                continue;
            }
            entry.read = true;
            let source = self.sources.get_mut(&entry.source).expect("entry belongs to a source");
            source.unread -= 1;
            changed = true;
        }
        if changed { Ok(()) } else { Err(OpError::NoChange) }
    }

    /// Checks every structural invariant, panicking on the first violation.
    /// Cheap enough for debug builds and the simulator; O(entries).
    pub fn assert_invariants(&self) {
        assert!(self.sources.len() <= SOURCES_MAX);
        assert!(self.entries.len() <= ENTRIES_MAX);
        assert_eq!(self.guids.len(), self.sources.len(), "guid index has one map per source");

        let mut unread: BTreeMap<SourceId, u32> = BTreeMap::new();
        let mut indexed = 0;
        for (id, source) in &self.sources {
            assert_eq!(*id, source.id);
            assert!(id.0 < self.next_source_id);
            assert!(source.title.len() <= TITLE_BYTES_MAX);
            let guids = self.guids.get(id).expect("every source has a guid index");
            assert!(guids.len() <= ENTRIES_PER_SOURCE_MAX, "source {id:?} exceeds its entry limit");
            indexed += guids.len();
            for (guid, entry_id) in guids {
                let entry = self.entries.get(entry_id).expect("guid index points at an entry");
                assert_eq!(&entry.guid, guid);
                assert_eq!(entry.source, *id);
            }
            unread.insert(*id, 0);
        }
        assert_eq!(indexed, self.entries.len(), "every entry is indexed exactly once");

        for (id, entry) in &self.entries {
            assert_eq!(*id, entry.id);
            assert!(id.0 < self.next_entry_id);
            assert!(
                entry.published <= entry.last_seen,
                "entries are never dated after first fetch"
            );
            let count = unread.get_mut(&entry.source).expect("entry belongs to a source");
            if !entry.read {
                *count += 1;
            }
        }
        for (id, source) in &self.sources {
            assert_eq!(Some(&source.unread), unread.get(id), "unread count of {id:?} drifted");
        }

        let mut urls: Vec<String> =
            self.sources.values().map(|source| source.kind.feed_url()).collect();
        urls.sort_unstable();
        let total = urls.len();
        urls.dedup();
        assert_eq!(urls.len(), total, "two sources share a feed URL");
    }

    /// The serialisable form of this library.
    #[must_use]
    pub fn to_data(&self) -> LibraryData {
        LibraryData {
            next_source_id: self.next_source_id,
            next_entry_id: self.next_entry_id,
            sources: self.sources.values().cloned().collect(),
            entries: self.entries.values().cloned().collect(),
        }
    }

    /// Rebuilds a library, including derived indexes, from its serialised form.
    ///
    /// Snapshots are checksummed, so inconsistency here means a bug or an
    /// incompatible version; it is reported rather than trusted.
    ///
    /// # Errors
    ///
    /// Describes the first inconsistency found.
    pub fn from_data(data: LibraryData) -> Result<Self, String> {
        let mut library = Self {
            next_source_id: data.next_source_id,
            next_entry_id: data.next_entry_id,
            sources: BTreeMap::new(),
            entries: BTreeMap::new(),
            guids: BTreeMap::new(),
        };
        if data.sources.len() > SOURCES_MAX || data.entries.len() > ENTRIES_MAX {
            return Err("snapshot exceeds library limits".to_owned());
        }
        for mut source in data.sources {
            if source.id.0 >= library.next_source_id || library.sources.contains_key(&source.id) {
                return Err(format!("snapshot has an invalid source id {:?}", source.id));
            }
            source.unread = 0;
            library.guids.insert(source.id, BTreeMap::new());
            library.sources.insert(source.id, source);
        }
        for entry in data.entries {
            let invalid = entry.id.0 >= library.next_entry_id
                || library.entries.contains_key(&entry.id)
                || entry.published > entry.last_seen;
            let (Some(guids), Some(source)) =
                (library.guids.get_mut(&entry.source), library.sources.get_mut(&entry.source))
            else {
                return Err(format!("snapshot entry {:?} has no source", entry.id));
            };
            if invalid || guids.insert(entry.guid.clone(), entry.id).is_some() {
                return Err(format!("snapshot has an invalid entry {:?}", entry.id));
            }
            if guids.len() > ENTRIES_PER_SOURCE_MAX {
                return Err(format!("snapshot source {:?} exceeds its entry limit", entry.source));
            }
            if !entry.read {
                source.unread += 1;
            }
            library.entries.insert(entry.id, entry);
        }
        library.assert_invariants();
        Ok(library)
    }
}

/// A plain feed turns out to be a Substack on a custom domain.
fn substack_kind(feed_url: &str) -> Option<SourceKind> {
    let url = url::Url::parse(feed_url).ok()?;
    let kind = SourceKind::Substack { host: url.host_str()?.to_ascii_lowercase() };
    (kind.feed_url() == feed_url).then_some(kind)
}

fn window_millis() -> u64 {
    u64::try_from(TODAY_WINDOW.as_millis()).expect("a day fits in u64 milliseconds")
}
