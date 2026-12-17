//! One seeded run: a user, a web, a disk, and a lot of bad luck.
//!
//! Each step advances the simulated clock, pumps the engine against the
//! simulated network, maybe performs a random user action, maybe crashes the
//! process, and then checks every invariant. A run ends with a quiet phase
//! (no faults) that checks liveness: every source must refresh successfully.

use core::fmt;

use buffer_engine::{Command, Engine};
use buffer_ingest::Discovery;
use buffer_library::{EntryId, FolderId, Library, Op, OpError, SourceId, View};
use buffer_model::{
    Clock, ENTRIES_PER_SOURCE_MAX, FOLDERS_MAX, JOURNAL_BATCH_MAX, Prng, SOURCES_MAX, SourceKind,
    TITLE_BYTES_MAX, Timestamp,
};
use buffer_storage::{Journal, JournalError};

use crate::{DiskFaults, SIM_EPOCH, SimClock, SimDisk, SimNetwork, SimWeb};

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;

/// Steps of the final fault-free phase, one simulated minute each. Long
/// enough for the slowest backoff (`BACKOFF_MAX` plus jitter) to expire.
const QUIET_STEPS: u64 = 3 * 60;

/// Attempts to reopen the journal after a crash; disk faults are transient.
const RECOVERY_ATTEMPTS_MAX: u32 = 16;

const FAULTY_DISK: DiskFaults = DiskFaults { append: 2, sync: 2, replace: 2 };
const HEALTHY_DISK: DiskFaults = DiskFaults { append: 0, sync: 0, replace: 0 };

/// Parameters of one run.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Decides everything about the run.
    pub seed: u64,
    /// Steps before the quiet phase.
    pub steps: u64,
}

/// What a run did, for the summary line.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// The seed run.
    pub seed: u64,
    /// Steps taken.
    pub steps: u64,
    /// User actions performed.
    pub actions: u64,
    /// Ops applied.
    pub ops: u64,
    /// Simulated process crashes.
    pub crashes: u64,
    /// Bytes of torn journal tail cut off by recovery.
    pub torn_bytes: usize,
    /// Fetches completed.
    pub fetches: u64,
    /// Sources at the end.
    pub sources: usize,
    /// Entries at the end.
    pub entries: usize,
    /// The most entries at any step.
    pub max_entries: usize,
    /// Bytes on the simulated disk at the end.
    pub disk_bytes: usize,
    /// Hash of the final library; equal seeds must give equal fingerprints.
    pub fingerprint: u64,
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "seed {:>20}: {} steps, {} actions, {} ops, {} fetches, {} crashes ({} torn bytes), \
             {} sources, {} entries (peak {}), disk {} KiB, fingerprint {:016x}",
            self.seed,
            self.steps,
            self.actions,
            self.ops,
            self.fetches,
            self.crashes,
            self.torn_bytes,
            self.sources,
            self.entries,
            self.max_entries,
            self.disk_bytes / 1024,
            self.fingerprint
        )
    }
}

/// A run in progress: the user's luck, the world, and the app under test.
#[derive(Debug)]
pub struct Simulation {
    rng: Prng,
    clock: SimClock,
    network: SimNetwork,
    engine: Engine,
    disk: SimDisk,
    journal: Option<Journal<SimDisk>>,
    /// The library as of `checkpoint_seq`, the last op known to be durable.
    checkpoint: Library,
    checkpoint_seq: u64,
    /// Ops appended after the checkpoint, not yet known to be durable.
    pending: Vec<Op>,
    report: Report,
}

impl Simulation {
    fn new(seed: u64) -> Self {
        let mut rng = Prng::new(seed);
        let clock = SimClock::new(SIM_EPOCH);
        let network = SimNetwork::new(clock.clone(), SimWeb::new(rng.next_u64()), rng.next_u64());
        let disk = SimDisk::new(rng.next_u64(), FAULTY_DISK);
        let (journal, recovery) = Journal::open(disk.clone()).expect("an empty disk opens");
        assert_eq!(recovery.last_seq, 0);
        let engine = Engine::new(Library::default(), rng.next_u64(), clock.now());
        let simulation = Self {
            rng,
            clock,
            network,
            engine,
            disk,
            journal: Some(journal),
            checkpoint: Library::default(),
            checkpoint_seq: 0,
            pending: Vec::new(),
            report: Report { seed, ..Report::default() },
        };
        // First launch starts empty, as the app does: nothing to fetch.
        assert_eq!(simulation.engine.library().source_count(), 0);
        assert!(simulation.engine.next_wakeup().is_none());
        simulation
    }

    fn now(&self) -> Timestamp {
        self.clock.now()
    }

    fn journal(&mut self) -> &mut Journal<SimDisk> {
        self.journal.as_mut().expect("the journal is open between crashes")
    }

    fn step(&mut self) {
        let advance = if self.rng.chance(5) {
            self.rng.range(10 * MINUTE..3 * HOUR)
        } else {
            self.rng.range(SECOND..2 * MINUTE)
        };
        self.clock.advance(advance);
        self.pump();
        if self.rng.chance(30) {
            self.user_action();
            self.report.actions += 1;
        }
        if self.rng.chance(1) {
            self.crash_and_recover();
        }
        self.check();
    }

    fn pump(&mut self) {
        let now = self.now();
        let ops = self.engine.pump(&mut self.network, now);
        self.persist(&ops);
    }

    /// Journals ops the engine applied, tracking what is known durable.
    fn persist(&mut self, ops: &[Op]) {
        for batch in ops.chunks(JOURNAL_BATCH_MAX) {
            self.report.ops += u64::try_from(batch.len()).unwrap_or(0);
            self.pending.extend_from_slice(batch);
            // A failed append is not lost: it becomes durable with the next
            // successful one. Recovery checks hold either way.
            let _ = self.journal().append(batch);
            let durable = self.journal().durable_seq();
            let newly_durable = usize::try_from(durable - self.checkpoint_seq).unwrap_or(0);
            for op in self.pending.drain(..newly_durable) {
                self.checkpoint.apply(&op).expect("durable ops apply to the checkpoint");
            }
            self.checkpoint_seq = durable;
        }
    }

    fn command(&mut self, command: Command) -> Result<(), OpError> {
        let now = self.now();
        let ops = self.engine.command(command, now)?;
        self.persist(&ops);
        Ok(())
    }

    fn user_action(&mut self) {
        match self.rng.range(0..100) {
            0..25 => self.add_from_input(),
            25..30 => self.import_opml(),
            30..32 => self.remove_source(),
            32..36 => self.add_folder(),
            36..38 => self.rename_folder(),
            38..39 => self.remove_folder(),
            39..42 => self.rename_source(),
            42..46 => self.move_source(),
            46..48 => self.export_opml(),
            48..70 => self.toggle_read(),
            70..80 => self.toggle_star(),
            80..85 => self.mark_read(),
            _ => self.refresh(),
        }
    }

    fn add_from_input(&mut self) {
        let input = Self::random_input(&mut self.rng);
        let Ok(kind) = Discovery::parse_input(&input) else { return };
        Self::assert_round_trips(&kind);
        let folder = self.random_folder();
        let name = self.rng.chance(20).then(|| Self::random_name(&mut self.rng));
        let library = self.engine.library();
        let duplicate = library.find_source(&kind).is_some();
        let full = library.source_count() >= SOURCES_MAX;
        let command = Command::AddSource { kind: kind.clone(), folder, name: name.clone() };
        match self.command(command) {
            Ok(()) => assert!(!duplicate && !full),
            Err(OpError::DuplicateSource(_)) => assert!(duplicate),
            Err(OpError::TooManySources) => assert!(full),
            Err(error) => panic!("unexpected rejection of {input:?}: {error}"),
        }
        if duplicate || full {
            return;
        }
        let library = self.engine.library();
        let source = library.find_source(&kind).and_then(|id| library.source(id));
        let source = source.expect("an added source is followed");
        assert_eq!(source.folder, folder);
        let name = name.map(|name| Library::clean_name(&name)).filter(|name| !name.is_empty());
        assert_eq!(source.custom_name, name);
    }

    fn import_opml(&mut self) {
        let document = Self::random_opml(&mut self.rng);
        let Ok(import) = buffer_opml::Opml::parse(document.as_bytes()) else { return };
        self.import(import);
    }

    fn import(&mut self, import: buffer_opml::OpmlImport) {
        assert!(import.feeds.len() <= SOURCES_MAX);
        let before = self.engine.library().source_count();
        let feeds = import.feeds.clone();
        match self.command(Command::Import(import.feeds)) {
            Ok(()) => assert!(self.engine.library().source_count() > before),
            Err(OpError::NoChange | OpError::TooManySources | OpError::TooManyFolders) => {
                assert_eq!(self.engine.library().source_count(), before);
            }
            Err(error) => panic!("unexpected import rejection: {error}"),
        }
        // Every listed feed is followed now, in its folder, unless it was
        // followed before or a limit stopped the import.
        let library = self.engine.library();
        let limited =
            library.source_count() == SOURCES_MAX || library.folders().count() == FOLDERS_MAX;
        for feed in feeds {
            let Some(source) = library.find_source(&feed.kind).and_then(|id| library.source(id))
            else {
                assert!(limited, "{} was not imported", feed.kind.feed_url());
                continue;
            };
            if source.added_at == self.clock.now() && feed.folder.is_some() {
                let folder = source.folder.and_then(|id| library.folder(id));
                let expected = feed.folder.as_deref().map(str::to_lowercase);
                assert_eq!(folder.map(|folder| folder.name.to_lowercase()), expected);
            }
        }
    }

    /// Exports the library and reads it back: the same feeds, in the same
    /// folders. Importing it changes nothing.
    fn export_opml(&mut self) {
        let library = self.engine.library();
        let document = buffer_opml::Opml::export(library);
        if library.source_count() == 0 {
            assert_eq!(
                buffer_opml::Opml::parse(document.as_bytes()),
                Err(buffer_opml::OpmlError::Empty)
            );
            return;
        }
        let import = buffer_opml::Opml::parse(document.as_bytes()).expect("exported OPML parses");
        assert_eq!(import.skipped, 0);
        assert_eq!(import.feeds.len(), library.source_count());
        for feed in &import.feeds {
            let id = library.find_source(&feed.kind).expect("exported feeds are followed");
            let source = library.source(id).expect("found");
            let folder = source.folder.and_then(|id| library.folder(id));
            assert_eq!(feed.folder.as_deref(), folder.map(|folder| folder.name.as_str()));
        }
        let seq = self.journal().last_seq();
        assert_eq!(self.command(Command::Import(import.feeds)), Err(OpError::NoChange));
        assert_eq!(self.journal().last_seq(), seq);
    }

    fn remove_source(&mut self) {
        let Some(source) = self.random_source() else { return };
        self.command(Command::RemoveSource(source)).expect("existing sources can be removed");
        assert!(self.engine.library().source(source).is_none());
        assert!(self.engine.library().entries().all(|entry| entry.source != source));
    }

    fn add_folder(&mut self) {
        let name = Self::random_name(&mut self.rng);
        let library = self.engine.library();
        let clean = Library::clean_name(&name);
        let taken = library.find_folder(&clean).is_some();
        let full = library.folders().count() >= FOLDERS_MAX;
        match self.command(Command::AddFolder(name.clone())) {
            Ok(()) => assert!(!clean.is_empty() && !taken && !full),
            Err(OpError::EmptyName) => assert_eq!(clean, ""),
            Err(OpError::DuplicateFolder(_)) => assert!(taken),
            Err(OpError::TooManyFolders) => assert!(full),
            Err(error) => panic!("unexpected rejection of folder {name:?}: {error}"),
        }
    }

    fn rename_folder(&mut self) {
        let Some(folder) = self.random_folder() else { return };
        let name = Self::random_name(&mut self.rng);
        let clean = Library::clean_name(&name);
        let library = self.engine.library();
        let current = library.folder(folder).expect("picked from library").name.clone();
        let other = library.find_folder(&clean).is_some_and(|other| other != folder);
        match self.command(Command::RenameFolder(folder, name.clone())) {
            Ok(()) => {
                assert!(!other && !clean.is_empty());
                let renamed = self.engine.library().folder(folder).expect("still there");
                assert_eq!(renamed.name, clean);
            }
            Err(OpError::NoChange) => assert_eq!(current, clean),
            Err(OpError::EmptyName) => assert_eq!(clean, ""),
            Err(OpError::DuplicateFolder(_)) => assert!(other),
            Err(error) => panic!("unexpected rejection of rename to {name:?}: {error}"),
        }
    }

    /// Deleting a folder deletes the feeds in it, and nothing else.
    fn remove_folder(&mut self) {
        let Some(folder) = self.random_folder() else { return };
        let library = self.engine.library();
        let inside: Vec<SourceId> = library.sources_in(Some(folder)).map(|s| s.id).collect();
        let others = library.source_count() - inside.len();
        self.command(Command::RemoveFolder(folder)).expect("existing folders can be removed");
        let library = self.engine.library();
        assert!(library.folder(folder).is_none());
        assert_eq!(library.source_count(), others);
        assert!(inside.iter().all(|id| library.source(*id).is_none()));
    }

    fn rename_source(&mut self) {
        let Some(source) = self.random_source() else { return };
        let name = self.rng.chance(70).then(|| Self::random_name(&mut self.rng));
        let before = self.engine.library().source(source).expect("picked").clone();
        match self.command(Command::RenameSource(source, name.clone())) {
            Ok(()) => assert_ne!(self.engine.library().source(source), Some(&before)),
            Err(OpError::NoChange) => {}
            Err(error) => panic!("unexpected rejection of rename to {name:?}: {error}"),
        }
        let after = self.engine.library().source(source).expect("renaming keeps it");
        let expected = name.map(|name| Library::clean_name(&name)).filter(|name| !name.is_empty());
        match expected {
            Some(name) => assert_eq!(after.name(), name),
            None => assert_eq!(after.custom_name, None),
        }
    }

    fn move_source(&mut self) {
        let Some(source) = self.random_source() else { return };
        let folder = self.random_folder();
        let before = self.engine.library().source(source).expect("picked").folder;
        match self.command(Command::MoveSource(source, folder)) {
            Ok(()) => assert_ne!(before, folder),
            Err(OpError::NoChange) => assert_eq!(before, folder),
            Err(error) => panic!("unexpected rejection of move: {error}"),
        }
        assert_eq!(self.engine.library().source(source).expect("moving keeps it").folder, folder);
    }

    fn toggle_read(&mut self) {
        let Some(entry) = self.random_entry() else { return };
        let read = !self.engine.library().entry(entry).expect("picked from library").read;
        let unread_before = self.engine.library().unread_total();
        self.command(Command::SetRead(entry, read)).expect("toggling always changes state");
        let unread_after = self.engine.library().unread_total();
        assert_eq!(unread_after + u32::from(read), unread_before + u32::from(!read));
        // Setting the same state again is a no-op that journals nothing.
        let seq = self.journal().last_seq();
        assert_eq!(self.command(Command::SetRead(entry, read)), Err(OpError::NoChange));
        assert_eq!(self.journal().last_seq(), seq);
    }

    fn toggle_star(&mut self) {
        let Some(entry) = self.random_entry() else { return };
        let starred = !self.engine.library().entry(entry).expect("picked from library").starred;
        self.command(Command::SetStarred(entry, starred)).expect("toggling always changes state");
    }

    /// Marks a timeline read, or the part of it below a random entry, as
    /// "mark all read" and "mark older read" do.
    fn mark_read(&mut self) {
        let Some(view) = self.random_view() else { return };
        let now = self.now();
        let mut listed = self.engine.library().entries_in(view, now);
        if self.rng.chance(50) && !listed.is_empty() {
            let selected = self.rng.index(listed.len());
            listed.drain(..=selected);
        }
        let library = self.engine.library();
        let unread = listed.iter().filter(|id| library.entry(**id).is_some_and(|e| !e.read));
        let marking = u32::try_from(unread.count()).expect("bounded by ENTRIES_MAX");
        let unread_before = library.unread_total();

        let result = self.command(Command::MarkRead(listed.clone()));
        assert_eq!(result.is_ok(), marking > 0);
        let library = self.engine.library();
        assert_eq!(library.unread_total() + marking, unread_before);
        assert!(listed.iter().filter_map(|id| library.entry(*id)).all(|entry| entry.read));
    }

    fn refresh(&mut self) {
        let scope = if self.rng.chance(50) { self.random_source() } else { None };
        self.command(Command::Refresh(scope)).expect("refreshing existing sources succeeds");
    }

    fn random_source(&mut self) -> Option<SourceId> {
        let ids: Vec<SourceId> = self.engine.library().sources().map(|source| source.id).collect();
        (!ids.is_empty()).then(|| *self.rng.pick(&ids))
    }

    /// A folder, or `None` (the top level) half the time.
    fn random_folder(&mut self) -> Option<FolderId> {
        let ids: Vec<FolderId> = self.engine.library().folders().map(|folder| folder.id).collect();
        (!ids.is_empty() && self.rng.chance(50)).then(|| *self.rng.pick(&ids))
    }

    fn random_view(&mut self) -> Option<View> {
        Some(match self.rng.range(0..6) {
            0 => View::All,
            1 => View::Unread,
            2 => View::Starred,
            3 => View::Today,
            4 => View::Folder(self.random_folder()?),
            _ => View::Source(self.random_source()?),
        })
    }

    fn random_entry(&mut self) -> Option<EntryId> {
        let view = self.random_view()?;
        let entries = self.engine.library().entries_in(view, self.now());
        (!entries.is_empty()).then(|| *self.rng.pick(&entries))
    }

    /// Kills the process at an arbitrary point and restarts it from disk.
    fn crash_and_recover(&mut self) {
        self.report.crashes += 1;
        drop(self.journal.take());
        self.disk.crash();
        self.network.crash();

        let mut attempts = 0;
        let (journal, recovery) = loop {
            attempts += 1;
            match Journal::open(self.disk.clone()) {
                Ok(opened) => break opened,
                // Disk faults are transient; the app's next launch retries too.
                Err(JournalError::Disk(error)) => {
                    assert!(attempts < RECOVERY_ATTEMPTS_MAX, "recovery keeps failing: {error}");
                }
                Err(error) => panic!("a crash corrupted the library: {error}"),
            }
        };

        // Recovery must land on a state between the last acknowledged op and
        // the last appended one, and be exactly that state.
        let recovered = recovery.last_seq;
        let appended = self.checkpoint_seq + u64::try_from(self.pending.len()).unwrap_or(0);
        assert!(
            (self.checkpoint_seq..=appended).contains(&recovered),
            "recovered op {recovered}, but ops {}..={appended} were possible",
            self.checkpoint_seq
        );
        let replayed = usize::try_from(recovered - self.checkpoint_seq).unwrap_or(0);
        for op in self.pending.drain(..replayed) {
            self.checkpoint.apply(&op).expect("replayed ops apply");
        }
        assert!(journal.replica() == &self.checkpoint, "recovered library differs from history");

        self.pending.clear();
        self.checkpoint_seq = recovered;
        self.report.torn_bytes += recovery.torn_bytes;
        let library = journal.replica().clone();
        self.journal = Some(journal);
        self.engine = Engine::new(library, self.rng.next_u64(), self.now());
    }

    /// No more faults: every source must catch up.
    fn quiesce(&mut self) {
        self.network.web_mut().set_faults(false);
        self.disk.set_faults(HEALTHY_DISK);
        let quiet_start = self.now();
        for _ in 0..QUIET_STEPS {
            self.clock.advance(MINUTE);
            self.pump();
            self.check();
        }
        let library = self.engine.library();
        for source in library.sources() {
            let shadowed = Self::discovered_feed(&source.kind)
                .and_then(|kind| library.find_source(&kind))
                .is_some_and(|other| other != source.id);
            if shadowed {
                continue; // Its page links to a feed another source already follows.
            }
            assert!(
                source.last_success.is_some_and(|at| at >= quiet_start),
                "source {:?} ({}) never recovered: {:?}",
                source.id,
                source.kind.feed_url(),
                source.last_failure
            );
        }
        assert_eq!(self.journal().durable_seq(), self.journal().last_seq());
    }

    fn check(&mut self) {
        let library = self.engine.library();
        library.assert_invariants();
        let replica = self.journal.as_ref().expect("journal open").replica();
        assert!(library == replica, "live library and journal replica diverged");
        assert_eq!(self.network.inflight(), self.engine.fetches_inflight());

        let now = self.clock.now();
        let all = library.entries_in(View::All, now);
        assert_eq!(all.len(), library.entry_count());
        assert_eq!(
            library.entries_in(View::Unread, now).len(),
            usize::try_from(library.unread_total()).unwrap_or(0)
        );
        assert_eq!(library.entries_in(View::Starred, now).len(), library.starred_total());
        let cutoff = Timestamp(now.0.saturating_sub(24 * HOUR)); // NetNewsWire's Today.
        let today = library.entries_in(View::Today, now);
        let expected =
            all.iter().filter(|id| library.entry(**id).is_some_and(|e| e.published >= cutoff));
        assert!(today.iter().copied().eq(expected.copied()), "Today is not the last day of All");
        // Folders and the top level partition the entries.
        let mut foldered = 0;
        let folders: Vec<FolderId> = library.folders().map(|folder| folder.id).collect();
        for folder in &folders {
            let listed = library.entries_in(View::Folder(*folder), now);
            assert!(listed.iter().all(|id| {
                let entry = library.entry(*id).expect("listed");
                library.source(entry.source).is_some_and(|source| source.folder == Some(*folder))
            }));
            foldered += listed.len();
        }
        let top_level: usize = library
            .sources_in(None)
            .map(|source| library.entries_in(View::Source(source.id), now).len())
            .sum();
        assert_eq!(foldered + top_level, all.len(), "every entry is in exactly one place");
        assert!(
            library.entries().all(|entry| entry.title.chars().any(char::is_alphanumeric)),
            "untitled posts are titled by their text"
        );
        if library.source_count() == 0 {
            assert!(all.is_empty() && library.unread_total() == 0, "an empty library is empty");
        }
        let views = folders.iter().map(|id| View::Folder(*id)).chain([View::Today, View::Starred]);
        for view in views {
            let listed = library.entries_in(view, now);
            let unread = listed.iter().filter(|id| library.entry(**id).is_some_and(|e| !e.read));
            assert_eq!(usize::try_from(library.unread_in(view, now)).unwrap_or(0), unread.count());
        }
        let newest_first = all.windows(2).all(|pair| {
            let first = library.entry(pair[0]).expect("listed");
            let second = library.entry(pair[1]).expect("listed");
            (first.published, first.id) > (second.published, second.id)
        });
        assert!(newest_first, "entries are not sorted newest first");
        for source in library.sources() {
            let count = library.entries_in(View::Source(source.id), now).len();
            assert!(count <= ENTRIES_PER_SOURCE_MAX);
        }

        self.report.max_entries = self.report.max_entries.max(library.entry_count());
    }

    fn finish(mut self) -> Report {
        let library = self.engine.library();
        self.report.sources = library.source_count();
        self.report.entries = library.entry_count();
        self.report.fetches = self.network.counts().0;
        self.report.disk_bytes = self.disk.size();
        let data = serde_json::to_vec(&library.to_data()).expect("libraries always serialise");
        self.report.fingerprint = buffer_model::Fnv1a::hash(&[&data]);
        self.report
    }
}

impl Simulation {
    /// Runs one seed to completion. Panics on the first invariant violation.
    #[must_use]
    pub fn run(options: Options) -> Report {
        let mut simulation = Self::new(options.seed);
        for _ in 0..options.steps {
            simulation.step();
        }
        simulation.quiesce();
        simulation.crash_and_recover();
        simulation.check();
        simulation.report.steps = options.steps;
        simulation.finish()
    }

    /// A name a user might give a folder or feed, good and bad.
    fn random_name(rng: &mut Prng) -> String {
        let n = rng.range(0..12);
        match rng.range(0..9) {
            0 => format!("Folder {n}"),
            1 => format!("FOLDER {n}"), // Same as above, ignoring case.
            2 => format!("  Folder\n\t{n}  "), // Same again, once cleaned.
            3 => String::new(),
            4 => "   ".to_owned(),
            5 => "Ünïcödé 🚀".to_owned(),
            6 => "x".repeat(TITLE_BYTES_MAX + 50),
            7 => format!("News & <Views> \"{n}\""),
            _ => format!("Reading {n}"),
        }
    }

    /// Text a user might type into the Add Feed sheet, good and bad.
    fn random_input(rng: &mut Prng) -> String {
        let n = rng.range(0..40);
        match rng.range(0..22) {
            0 => format!("https://hnrss.org/newest?points={n}"),
            1 => "https://hnrss.org/best".to_owned(),
            2 => "news.ycombinator.com/rss".to_owned(),
            3 => format!("ünïcödé{n}"),
            4 => "Hacker News".to_owned(),
            5 => format!("substack writer{n}"),
            6 => format!("writer{n}"),
            7 => format!("@writer{n}"),
            8 => format!("writer{n}.substack.com"),
            9 => format!("https://writer{n}.substack.com/p/some-post"),
            10 => format!("blog{n}.example/feed.xml"),
            11 => format!("http://blog{n}.example/atom.xml#fragment"),
            12 => format!("home{n}.example"),
            13 => "https://news.ycombinator.com/best".to_owned(),
            14 => "~/subscriptions.opml".to_owned(),
            15 => format!("substack substack{n}.example"),
            16 => "ftp://files.example/feed".to_owned(),
            17 => "   ".to_owned(),
            18 => "!!! not a feed ???".to_owned(),
            19 => "x".repeat(3_000),
            20 => "ünïcödé 🚀".to_owned(),
            _ => format!("https://blog{n}.example/rss"),
        }
    }

    /// An OPML document with good, bad, nested, and duplicate outlines.
    fn random_opml(rng: &mut Prng) -> String {
        let mut body = String::new();
        let count = if rng.chance(5) { 300 } else { rng.range(0..30) };
        for index in 0..count {
            let n = rng.range(0..60);
            let outline = match rng.range(0..10) {
                0 => format!(
                    "<outline text=\"w{n}\" type=\"rss\" xmlUrl=\"https://writer{n}.substack.com/feed\"/>"
                ),
                1 => format!("<outline xmlUrl=\"https://blog{n}.example/feed?a=1&amp;b=2\"/>"),
                2 => "<outline text=\"no url\"/>".to_owned(),
                3 => "<outline xmlUrl=\"not a url\"/>".to_owned(),
                4 => format!(
                    "<outline text=\"Folder {}\"><outline xmlUrl=\"https://nested{n}.example/feed\"/></outline>",
                    n % 5
                ),
                // Deep nesting: the feed goes into the outermost folder.
                9 => format!(
                    "<outline title=\"Deep {}\"><outline text=\"inner\"><outline text=\"innermost\">\
                 <outline xmlUrl=\"https://deep{n}.example/feed\"/></outline></outline></outline>",
                    n % 3
                ),
                5 => "<outline xmlUrl=\"https://hnrss.org/frontpage\"/>".to_owned(),
                6 => format!("<outline XMLURL=\"https://upper{n}.example/feed\"/>"),
                _ => format!("<outline xmlUrl=\"https://bulk{index}.example/feed\"/>"),
            };
            body.push_str(&outline);
        }
        let document = format!(
            "<?xml version=\"1.0\"?><opml version=\"2.0\"><head/><body>{body}</body></opml>"
        );
        if rng.chance(5) {
            return document[..document.len() / 2].to_owned(); // Truncated file.
        }
        document
    }

    /// The feed a synthetic home page links to, after its redirect to `www.`
    /// (see `SimWeb::serve`).
    fn discovered_feed(kind: &SourceKind) -> Option<SourceKind> {
        let SourceKind::Feed { url } = kind else { return None };
        let url = url::Url::parse(url).ok()?;
        let host = url.host_str()?;
        (host.starts_with("home") && url.path() == "/")
            .then(|| SourceKind::Feed { url: format!("https://www.{host}/feed.xml") })
    }

    /// What `Discovery::parse_input` returns must survive being typed back in.
    fn assert_round_trips(kind: &SourceKind) {
        let url = kind.feed_url();
        let parsed = url::Url::parse(&url).expect("feed URLs are absolute");
        assert!(matches!(parsed.scheme(), "http" | "https"));
        let custom_domain_substack =
            matches!(kind, SourceKind::Substack { host } if !host.ends_with(".substack.com"));
        if !custom_domain_substack {
            assert_eq!(Discovery::parse_input(&url), Ok(kind.clone()), "{url} does not round-trip");
        }
    }
}
