//! The library and the ops that change it.
//!
//! The library changes only through [`Library::apply`], one [`Op`] at a time.
//! Ops are deterministic: applying the same sequence to an empty library
//! always yields an equal library. The journal persists exactly the ops that
//! applied successfully, and recovery replays them.

use core::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::Arc;

use buffer_ingest::{FetchedEntry, FetchedFeed, HnMeta};
use buffer_model::{
    Article, Bounded, ENTRIES_MAX, ENTRIES_PER_SOURCE_MAX, ERROR_BYTES_MAX, FEED_ITEMS_MAX,
    FOLDERS_MAX, SOURCES_MAX, SourceKind, TITLE_BYTES_MAX, Timestamp,
};
use serde::{Deserialize, Serialize};

/// Identifies a source for the lifetime of the library. Never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SourceId(pub u32);

/// Identifies a folder for the lifetime of the library. Never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct FolderId(pub u32);

/// A folder of sources. Folders do not nest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    /// Stable identity.
    pub id: FolderId,
    /// Display name: non-empty, unique ignoring case, one line.
    pub name: String,
}

/// Identifies an entry for the lifetime of the library. Never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EntryId(pub u64);

/// A subscribed feed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    /// Stable identity.
    pub id: SourceId,
    /// What the source is and where to fetch it.
    pub kind: SourceKind,
    /// The feed's own title, or a name derived from its URL.
    pub title: String,
    /// The name the user gave it, shown instead of `title`.
    pub custom_name: Option<String>,
    /// The folder it is in, or `None` at the top level.
    pub folder: Option<FolderId>,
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

impl Source {
    /// The name to show: the user's, else the feed's.
    #[must_use]
    pub fn name(&self) -> &str {
        self.custom_name.as_deref().unwrap_or(&self.title)
    }
}

/// A failed fetch, for display.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchFailure {
    /// When it failed.
    pub at: Timestamp,
    /// One human-readable line of at most [`ERROR_BYTES_MAX`] bytes.
    pub message: String,
}

/// One item from a source.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Stable identity.
    pub id: EntryId,
    /// The source it came from.
    pub source: SourceId,
    /// The feed's id for the item: unique within the source, at most
    /// [`buffer_model::GUID_BYTES_MAX`] bytes.
    pub guid: String,
    /// One line, never empty; an untitled post's first words.
    pub title: String,
    /// Link to the item on the web.
    pub url: Option<String>,
    /// One line, never empty when present.
    pub author: Option<String>,
    /// Publication time, never later than when it was first fetched.
    pub published: Timestamp,
    /// Last fetch that listed this entry.
    pub last_seen: Timestamp,
    /// The first paragraph as one line of at most
    /// [`buffer_model::SUMMARY_BYTES_MAX`] bytes; empty if it became the title.
    pub summary: String,
    /// The body, converted once at ingest; shared, never copied.
    pub article: Arc<Article>,
    /// Points and comments; Hacker News sources only.
    pub hn: Option<HnMeta>,
    /// Hash of the feed item, so an unchanged item is not merged again.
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
        /// The folder to put it in, or `None` for the top level.
        folder: Option<FolderId>,
        /// A name chosen by the user, if any.
        name: Option<String>,
    },
    /// Unsubscribe, deleting the source's entries.
    RemoveSource {
        /// Which source.
        source: SourceId,
    },
    /// Give a source a name of the user's, or `None` to use the feed's title.
    RenameSource {
        /// Which source.
        source: SourceId,
        /// The new name.
        name: Option<String>,
    },
    /// Move a source into a folder, or to the top level.
    MoveSource {
        /// Which source.
        source: SourceId,
        /// Its new folder.
        folder: Option<FolderId>,
    },
    /// Create an empty folder; it gets the next [`FolderId`].
    AddFolder {
        /// Its name.
        name: String,
    },
    /// Rename a folder.
    RenameFolder {
        /// Which folder.
        folder: FolderId,
        /// The new name.
        name: String,
    },
    /// Delete a folder and every source in it, as `NetNewsWire` does.
    RemoveFolder {
        /// Which folder.
        folder: FolderId,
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
    /// The library already has [`FOLDERS_MAX`] folders.
    #[error("you can have at most {FOLDERS_MAX} folders")]
    TooManyFolders,
    /// Another folder already has this name.
    #[error("there is already a folder named “{0}”")]
    DuplicateFolder(String),
    /// A folder name must contain something visible.
    #[error("a folder needs a name")]
    EmptyName,
    /// The folder does not exist (it may have been deleted).
    #[error("unknown folder")]
    UnknownFolder,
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
    /// Entries of every source in one folder.
    Folder(FolderId),
    /// One source's entries.
    Source(SourceId),
}

/// All reader state that persists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Library {
    next_folder_id: u32,
    next_source_id: u32,
    next_entry_id: u64,
    folders: BTreeMap<FolderId, Folder>,
    sources: BTreeMap<SourceId, Source>,
    entries: BTreeMap<EntryId, Entry>,
    /// Per source, guid to entry. Derived; rebuilt on load.
    guids: BTreeMap<SourceId, BTreeMap<String, EntryId>>,
}

/// The serialised form of a [`Library`], without derived indexes.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LibraryData {
    next_folder_id: u32,
    next_source_id: u32,
    next_entry_id: u64,
    folders: Vec<Folder>,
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
            Op::AddSource { kind, at, folder, name } => {
                self.add_source(kind, *at, *folder, name.as_deref())
            }
            Op::RemoveSource { source } => self.remove_source(*source),
            Op::RenameSource { source, name } => self.rename_source(*source, name.as_deref()),
            Op::MoveSource { source, folder } => self.move_source(*source, *folder),
            Op::AddFolder { name } => self.add_folder(name),
            Op::RenameFolder { folder, name } => self.rename_folder(*folder, name),
            Op::RemoveFolder { folder } => self.remove_folder(*folder),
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

    /// The folder with this id.
    #[must_use]
    pub fn folder(&self, id: FolderId) -> Option<&Folder> {
        self.folders.get(&id)
    }

    /// All folders, by id.
    pub fn folders(&self) -> impl Iterator<Item = &Folder> {
        self.folders.values()
    }

    /// The folder named `name`, ignoring case.
    #[must_use]
    pub fn find_folder(&self, name: &str) -> Option<FolderId> {
        let name = Self::clean_name(name);
        self.folders
            .values()
            .find(|folder| folder.name.to_lowercase() == name.to_lowercase())
            .map(|folder| folder.id)
    }

    /// The sources in a folder, or at the top level for `None`.
    pub fn sources_in(&self, folder: Option<FolderId>) -> impl Iterator<Item = &Source> {
        self.sources.values().filter(move |source| source.folder == folder)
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
        let today = Timestamp(now.0.saturating_sub(Self::window_millis()));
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
            View::Folder(folder) => self
                .entries
                .values()
                .filter(|entry| self.sources[&entry.source].folder == Some(folder))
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
            View::Folder(folder) => self.sources_in(Some(folder)).map(|source| source.unread).sum(),
            View::Starred => self.count_unread(|entry| entry.starred),
            View::Today => {
                let today = Timestamp(now.0.saturating_sub(Self::window_millis()));
                self.count_unread(|entry| entry.published >= today)
            }
        }
    }

    fn count_unread(&self, listed: impl Fn(&Entry) -> bool) -> u32 {
        let unread = self.entries.values().filter(|entry| !entry.read && listed(entry)).count();
        u32::try_from(unread).expect("entries are bounded by ENTRIES_MAX")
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

    fn add_source(
        &mut self,
        kind: &SourceKind,
        at: Timestamp,
        folder: Option<FolderId>,
        name: Option<&str>,
    ) -> Result<(), OpError> {
        if self.sources.len() >= SOURCES_MAX {
            return Err(OpError::TooManySources);
        }
        if folder.is_some_and(|folder| !self.folders.contains_key(&folder)) {
            return Err(OpError::UnknownFolder);
        }
        if self.find_source(kind).is_some() {
            return Err(OpError::DuplicateSource(kind.default_title()));
        }
        let id = SourceId(self.next_source_id);
        self.next_source_id += 1;
        let source = Source {
            id,
            kind: kind.clone(),
            title: Bounded::clean_line(&kind.default_title(), TITLE_BYTES_MAX),
            custom_name: name.map(Self::clean_name).filter(|name| !name.is_empty()),
            folder,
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

    fn rename_source(&mut self, id: SourceId, name: Option<&str>) -> Result<(), OpError> {
        let source = self.sources.get_mut(&id).ok_or(OpError::UnknownSource)?;
        // An empty name, or the feed's own, means "use the feed's title".
        let name =
            name.map(Self::clean_name).filter(|name| !name.is_empty() && *name != source.title);
        if source.custom_name == name {
            return Err(OpError::NoChange);
        }
        source.custom_name = name;
        Ok(())
    }

    fn move_source(&mut self, id: SourceId, folder: Option<FolderId>) -> Result<(), OpError> {
        if folder.is_some_and(|folder| !self.folders.contains_key(&folder)) {
            return Err(OpError::UnknownFolder);
        }
        let source = self.sources.get_mut(&id).ok_or(OpError::UnknownSource)?;
        if source.folder == folder {
            return Err(OpError::NoChange);
        }
        source.folder = folder;
        Ok(())
    }

    fn add_folder(&mut self, name: &str) -> Result<(), OpError> {
        if self.folders.len() >= FOLDERS_MAX {
            return Err(OpError::TooManyFolders);
        }
        let name = self.checked_folder_name(name, None)?;
        let id = FolderId(self.next_folder_id);
        self.next_folder_id += 1;
        self.folders.insert(id, Folder { id, name });
        Ok(())
    }

    fn rename_folder(&mut self, id: FolderId, name: &str) -> Result<(), OpError> {
        let current = self.folders.get(&id).ok_or(OpError::UnknownFolder)?;
        if current.name == Self::clean_name(name) {
            return Err(OpError::NoChange);
        }
        let name = self.checked_folder_name(name, Some(id))?;
        self.folders.get_mut(&id).ok_or(OpError::UnknownFolder)?.name = name;
        Ok(())
    }

    /// Cleans a folder name and checks it is usable for folder `id`.
    fn checked_folder_name(&self, name: &str, id: Option<FolderId>) -> Result<String, OpError> {
        let name = Self::clean_name(name);
        if name.is_empty() {
            return Err(OpError::EmptyName);
        }
        match self.find_folder(&name) {
            Some(other) if Some(other) != id => Err(OpError::DuplicateFolder(name)),
            _ => Ok(name),
        }
    }

    fn remove_folder(&mut self, id: FolderId) -> Result<(), OpError> {
        self.folders.remove(&id).ok_or(OpError::UnknownFolder)?;
        let inside: Vec<SourceId> = self.sources_in(Some(id)).map(|source| source.id).collect();
        for source in inside {
            self.remove_source(source).expect("listed sources exist");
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
        if let Some(title) = &feed.title {
            source.title = Bounded::clean_line(title, TITLE_BYTES_MAX);
        }
        if feed.site_url.is_some() {
            source.site_url.clone_from(&feed.site_url);
        }
        if let SourceKind::Feed { url } = &source.kind
            && feed.is_substack
            && let Some(kind) = Self::substack_kind(url)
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
            Some(FetchFailure { at, message: Bounded::clean_line(message, ERROR_BYTES_MAX) });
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
        assert!(self.folders.len() <= FOLDERS_MAX);
        let mut names = BTreeMap::new();
        for (id, folder) in &self.folders {
            assert_eq!(*id, folder.id);
            assert!(id.0 < self.next_folder_id);
            assert!(!folder.name.is_empty() && folder.name.len() <= TITLE_BYTES_MAX);
            assert_eq!(folder.name, Self::clean_name(&folder.name), "folder names are clean");
            let duplicate = names.insert(folder.name.to_lowercase(), *id);
            assert!(duplicate.is_none(), "two folders are named {:?}", folder.name);
        }
        assert_eq!(self.guids.len(), self.sources.len(), "guid index has one map per source");

        let mut unread: BTreeMap<SourceId, u32> = BTreeMap::new();
        let mut indexed = 0;
        for (id, source) in &self.sources {
            assert_eq!(*id, source.id);
            assert!(id.0 < self.next_source_id);
            assert!(source.title.len() <= TITLE_BYTES_MAX);
            if let Some(name) = &source.custom_name {
                assert!(!name.is_empty() && name.len() <= TITLE_BYTES_MAX);
            }
            if let Some(folder) = source.folder {
                assert!(self.folders.contains_key(&folder), "source {id:?} is in a deleted folder");
            }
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
            next_folder_id: self.next_folder_id,
            next_source_id: self.next_source_id,
            next_entry_id: self.next_entry_id,
            folders: self.folders.values().cloned().collect(),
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
            next_folder_id: data.next_folder_id,
            next_source_id: data.next_source_id,
            next_entry_id: data.next_entry_id,
            folders: BTreeMap::new(),
            sources: BTreeMap::new(),
            entries: BTreeMap::new(),
            guids: BTreeMap::new(),
        };
        if data.sources.len() > SOURCES_MAX
            || data.entries.len() > ENTRIES_MAX
            || data.folders.len() > FOLDERS_MAX
        {
            return Err("snapshot exceeds library limits".to_owned());
        }
        for folder in data.folders {
            if folder.id.0 >= library.next_folder_id || library.folders.contains_key(&folder.id) {
                return Err(format!("snapshot has an invalid folder id {:?}", folder.id));
            }
            library.folders.insert(folder.id, folder);
        }
        for mut source in data.sources {
            if source.id.0 >= library.next_source_id || library.sources.contains_key(&source.id) {
                return Err(format!("snapshot has an invalid source id {:?}", source.id));
            }
            source.unread = 0;
            if source.folder.is_some_and(|folder| !library.folders.contains_key(&folder)) {
                return Err(format!("snapshot source {:?} is in a missing folder", source.id));
            }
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

impl Library {
    /// A plain feed turns out to be a Substack on a custom domain.
    fn substack_kind(feed_url: &str) -> Option<SourceKind> {
        let url = url::Url::parse(feed_url).ok()?;
        let kind = SourceKind::Substack { host: url.host_str()?.to_ascii_lowercase() };
        (kind.feed_url() == feed_url).then_some(kind)
    }

    fn window_millis() -> u64 {
        u64::try_from(TODAY_WINDOW.as_millis()).expect("a day fits in u64 milliseconds")
    }

    /// A user-typed name as stored: one line, trimmed, bounded.
    #[must_use]
    pub fn clean_name(name: &str) -> String {
        Bounded::clean_line(name, TITLE_BYTES_MAX)
    }
}
