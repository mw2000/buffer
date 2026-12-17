//! Scenarios that drive the windowless stack against the fixture server.

use std::collections::HashSet;

use buffer_engine::Command;
use buffer_ingest::Discovery;
use buffer_library::{EntryId, Library, Source, View};
use buffer_model::SourceKind;

use crate::{Server, Stack};

/// The end-to-end scenarios, each a check of the real stack.
#[derive(Clone, Copy, Debug)]
pub struct Scenarios;

/// The three formats: path, the feed's title, and how many items it lists.
const FORMATS: [(&str, &str, usize); 3] = [
    ("/rss.xml", "Fixture RSS", 3),
    ("/atom.xml", "Fixture Atom", 2),
    ("/feed.json", "Fixture JSON", 2),
];

impl Scenarios {
    /// Every format ingests: titles, entries, links, and untitled posts.
    ///
    /// # Errors
    ///
    /// Describes the first thing that did not hold.
    pub fn formats(server: &Server) -> Result<(), String> {
        let mut stack = Self::subscribed(server, "formats", &FORMATS.map(|(path, ..)| path))?;
        let library = stack.library();
        for (path, title, count) in FORMATS {
            let source = Self::source_at(library, &server.url(path))?;
            Self::ensure(source.title == title, || format!("{path}: title {:?}", source.title))?;
            Self::ensure(source.last_success.is_some(), || {
                format!("{path}: {:?}", source.last_failure)
            })?;
            let listed = library.entries_in(View::Source(source.id), Stack::now()).len();
            Self::ensure(listed == count, || {
                format!("{path}: {listed} entries, expected {count}")
            })?;
        }
        let first = Self::entry_by_guid(library, "rss-1")?;
        Self::ensure(first.url.as_deref() == Some(server.url("/posts/1").as_str()), || {
            format!("rss-1 links to {:?}", first.url)
        })?;
        let untitled = Self::entry_by_guid(library, "rss-3")?;
        Self::ensure(untitled.title.starts_with("An untitled post"), || {
            format!("untitled post titled {:?}", untitled.title)
        })?;
        Self::ensure(library.unread_total() == 7, || format!("{} unread", library.unread_total()))?;
        library.assert_invariants();
        stack.settle()
    }

    /// Refetching feeds whose items have not changed adds and unreads nothing.
    ///
    /// # Errors
    ///
    /// Describes the first thing that did not hold.
    pub fn refresh(server: &Server) -> Result<(), String> {
        let mut stack = Self::subscribed(server, "refresh", &["/rss.xml"])?;
        let before = stack.library().clone();
        let hits = server.hits("/rss.xml");
        stack.command(Command::Refresh(None)).map_err(|error| error.to_string())?;
        stack.settle()?;
        let after = stack.library();
        Self::ensure(server.hits("/rss.xml") > hits, || "the refresh never fetched".to_owned())?;
        Self::ensure(after.entry_count() == before.entry_count(), || {
            format!("{} entries became {}", before.entry_count(), after.entry_count())
        })?;
        Self::ensure(after.unread_total() == before.unread_total(), || {
            format!("{} unread became {}", before.unread_total(), after.unread_total())
        })?;
        Ok(())
    }

    /// Adding a web page subscribes to the feed its `<head>` links to.
    ///
    /// # Errors
    ///
    /// Describes the first thing that did not hold.
    pub fn discovery(server: &Server) -> Result<(), String> {
        let stack = Self::subscribed(server, "discovery", &["/blog"])?;
        let library = stack.library();
        Self::ensure(library.source_count() == 1, || {
            format!("{} sources", library.source_count())
        })?;
        let source = Self::source_at(library, &server.url("/blog/feed.xml"))?;
        Self::ensure(source.title == "Fixture Blog", || format!("title {:?}", source.title))?;
        let entries = library.entries_in(View::Source(source.id), Stack::now());
        Self::ensure(entries.len() == 2, || format!("{} entries", entries.len()))?;
        let fetched_at = source.last_success.unwrap_or_default();
        for id in entries {
            let published = library.entry(id).map(|entry| entry.published).unwrap_or_default();
            Self::ensure(published <= fetched_at, || {
                format!("undated entry published {published:?}")
            })?;
        }
        Ok(())
    }

    /// Every way a feed can be bad: each fails with a reason and no entries.
    ///
    /// # Errors
    ///
    /// Describes the first thing that did not hold.
    pub fn failures(server: &Server) -> Result<(), String> {
        let cases = [
            ("/garbage", "not a feed"),
            ("/missing", "404"),
            ("/huge", "too large"),
            ("/loop", ""),
        ];
        let stack = Self::subscribed(server, "failures", &cases.map(|(path, _)| path))?;
        let library = stack.library();
        Self::ensure(library.entry_count() == 0, || format!("{} entries", library.entry_count()))?;
        for (path, reason) in cases {
            let source = Self::source_at(library, &server.url(path))?;
            let Some(failure) = &source.last_failure else {
                return Err(format!("{path}: no failure recorded"));
            };
            Self::ensure(source.last_success.is_none(), || format!("{path}: succeeded"))?;
            Self::ensure(failure.message.to_lowercase().contains(reason), || {
                format!("{path}: failed with {:?}, expected {reason:?}", failure.message)
            })?;
        }
        Ok(())
    }

    /// An OPML file imports into folders, skipping duplicates, and the export
    /// of the result lists the same feeds in the same folders.
    ///
    /// # Errors
    ///
    /// Describes the first thing that did not hold.
    pub fn opml(server: &Server) -> Result<(), String> {
        let import = buffer_opml::Opml::parse(&server.body("/subscriptions.opml"))
            .map_err(|e| e.to_string())?;
        Self::ensure(import.feeds.len() == 3, || format!("{} distinct feeds", import.feeds.len()))?;
        let dir = Stack::scratch_dir("opml")?;
        let (mut stack, _) = Stack::open(&dir)?;
        stack.command(Command::Import(import.feeds)).map_err(|error| error.to_string())?;
        stack.settle()?;
        let library = stack.library();
        Self::ensure(library.source_count() == 3, || {
            format!("{} sources", library.source_count())
        })?;
        let folder = library.find_folder("Formats").ok_or("no Formats folder")?;
        let in_folder = library.sources_in(Some(folder)).count();
        Self::ensure(in_folder == 2, || format!("{in_folder} sources in Formats"))?;
        let unfetched = library.sources().filter(|source| source.last_success.is_none()).count();
        Self::ensure(unfetched == 0, || format!("{unfetched} imported feeds never fetched"))?;

        let exported = buffer_opml::Opml::parse(buffer_opml::Opml::export(library).as_bytes())
            .map_err(|e| e.to_string())?;
        let listed: HashSet<(SourceKind, Option<String>)> =
            exported.feeds.into_iter().map(|feed| (feed.kind, feed.folder)).collect();
        let subscribed: HashSet<(SourceKind, Option<String>)> = library
            .sources()
            .map(|source| {
                let folder = source.folder.and_then(|id| library.folder(id));
                (source.kind.clone(), folder.map(|folder| folder.name.clone()))
            })
            .collect();
        Self::ensure(listed == subscribed, || {
            format!("exported {listed:?}, subscribed {subscribed:?}")
        })
    }

    /// Read and star state survives a restart, a compaction, and a journal
    /// whose last record was cut off mid-write.
    ///
    /// # Errors
    ///
    /// Describes the first thing that did not hold.
    pub fn recovery(server: &Server) -> Result<(), String> {
        let dir = Stack::scratch_dir("recovery")?;
        let mut stack = Self::subscribed_in(server, &dir, &["/rss.xml"])?;
        let [read, starred] = Self::first_two(stack.library())?;
        Self::run(&mut stack, Command::SetRead(read, true))?;
        Self::run(&mut stack, Command::SetStarred(starred, true))?;
        let saved = stack.library().clone();
        drop(stack);

        let (mut journal, recovery) = Stack::open_journal(&dir)?;
        Self::ensure(recovery.replayed > 0 && recovery.torn_bytes == 0, || {
            format!("{recovery:?}")
        })?;
        Self::ensure(journal.replica() == &saved, || "restart lost changes".to_owned())?;
        journal.compact().map_err(|error| error.to_string())?;
        drop(journal);

        let (mut stack, recovery) = Stack::open(&dir)?;
        Self::ensure(recovery.snapshot_seq > 0 && recovery.replayed == 0, || {
            format!("{recovery:?}")
        })?;
        Self::ensure(stack.library() == &saved, || "compaction lost changes".to_owned())?;
        Self::run(&mut stack, Command::SetStarred(starred, false))?;
        drop(stack);

        let path = dir.join(buffer_storage::FileName::Journal.as_str());
        let length = std::fs::metadata(&path).map_err(|error| error.to_string())?.len();
        let file =
            std::fs::OpenOptions::new().write(true).open(&path).map_err(|e| e.to_string())?;
        file.set_len(length.saturating_sub(3)).map_err(|error| error.to_string())?;
        drop(file);

        let (mut stack, recovery) = Stack::open(&dir)?;
        Self::ensure(recovery.torn_bytes > 0, || format!("{recovery:?}"))?;
        Self::ensure(stack.library() == &saved, || "the torn unstar was not cut off".to_owned())?;
        // A write after recovery must land where the torn record was cut off.
        Self::run(&mut stack, Command::SetRead(read, false))?;
        let unread = stack.library().clone();
        drop(stack);
        let (journal, _) = Stack::open_journal(&dir)?;
        Self::ensure(journal.replica() == &unread, || "a write after recovery was lost".to_owned())
    }

    /// A stack in a fresh directory named `name`, subscribed to `paths` and
    /// settled.
    fn subscribed(server: &Server, name: &str, paths: &[&str]) -> Result<Stack, String> {
        Self::subscribed_in(server, &Stack::scratch_dir(name)?, paths)
    }

    fn subscribed_in(
        server: &Server,
        dir: &std::path::Path,
        paths: &[&str],
    ) -> Result<Stack, String> {
        let (mut stack, _) = Stack::open(dir)?;
        for path in paths {
            let kind =
                Discovery::parse_input(&server.url(path)).map_err(|error| error.to_string())?;
            let command = Command::AddSource { kind, folder: None, name: None };
            stack.command(command).map_err(|error| format!("{path}: {error}"))?;
        }
        stack.settle()?;
        Ok(stack)
    }

    fn run(stack: &mut Stack, command: Command) -> Result<(), String> {
        stack.command(command).map_err(|error| error.to_string())
    }

    fn source_at<'a>(library: &'a Library, url: &str) -> Result<&'a Source, String> {
        library
            .sources()
            .find(|source| source.kind.feed_url() == url)
            .ok_or_else(|| format!("no source fetches {url}"))
    }

    fn entry_by_guid<'a>(
        library: &'a Library,
        guid: &str,
    ) -> Result<&'a buffer_library::Entry, String> {
        library.entries().find(|entry| entry.guid == guid).ok_or_else(|| format!("no entry {guid}"))
    }

    fn first_two(library: &Library) -> Result<[EntryId; 2], String> {
        let entries = library.entries_in(View::All, Stack::now());
        match entries.as_slice() {
            [first, second, ..] => Ok([*first, *second]),
            _ => Err(format!("{} entries, expected at least 2", entries.len())),
        }
    }

    /// `Ok` if `condition` holds, else the failure `message`.
    ///
    /// # Errors
    ///
    /// Returns `message()` when `condition` is false.
    pub fn ensure(condition: bool, message: impl FnOnce() -> String) -> Result<(), String> {
        if condition { Ok(()) } else { Err(message()) }
    }
}
