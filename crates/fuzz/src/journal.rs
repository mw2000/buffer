//! The journal target: recovery from damaged library files.
//!
//! A fixed history of user commands and fetches is journaled once, with a
//! compaction halfway, and every library state along the way is recorded.
//! Each input is that snapshot and journal, mutated. Recovery may refuse
//! the files, but if it accepts them it must yield one of the recorded
//! states, and a write after recovery must survive the next recovery.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::OnceLock;

use buffer_engine::{Command, Engine};
use buffer_ingest::FetchedFeed;
use buffer_library::{Library, Op, View};
use buffer_model::SourceKind;
use buffer_storage::{Disk, DiskError, FileName, Journal};

use crate::{Canned, FEED_URL, NOW};

/// The journal target: damaged library files must recover to a state that
/// existed, or not at all.
#[derive(Clone, Copy, Debug)]
pub struct JournalTarget;

/// Bytes of the input header that say where the snapshot ends.
const SPLIT_BYTES: usize = 4;

/// The recorded history: the files it left, and every state it passed.
#[derive(Debug)]
pub struct History {
    /// The snapshot file as written.
    pub snapshot: Vec<u8>,
    /// The journal file as written.
    pub journal: Vec<u8>,
    /// Every library state the history passed through.
    pub states: Vec<Library>,
}

/// A [`Disk`] in memory that never fails. Clones share the files.
#[derive(Clone, Debug, Default)]
pub struct MemDisk {
    /// The files, by name.
    pub files: Rc<RefCell<BTreeMap<FileName, Vec<u8>>>>,
}

impl Disk for MemDisk {
    fn read(&mut self, file: FileName) -> Result<Option<Vec<u8>>, DiskError> {
        Ok(self.files.borrow().get(&file).cloned())
    }

    fn append(&mut self, file: FileName, bytes: &[u8]) -> Result<(), DiskError> {
        self.files.borrow_mut().entry(file).or_default().extend_from_slice(bytes);
        Ok(())
    }

    fn sync(&mut self, _file: FileName) -> Result<(), DiskError> {
        Ok(())
    }

    fn replace(&mut self, file: FileName, bytes: &[u8]) -> Result<(), DiskError> {
        self.files.borrow_mut().insert(file, bytes.to_vec());
        Ok(())
    }
}

impl JournalTarget {
    /// Tokens worth splicing into library files.
    pub const TOKENS: &[&str] = &[
        "BUFSNAP1",
        "BUFJ",
        "JFUB",
        "\"seq\":",
        "\"read\":true",
        "\"starred\":false",
        "{\"AddFolder\"",
        "null",
        "}",
        "\u{0}\u{0}\u{0}\u{0}",
        "\u{ff}\u{ff}\u{ff}\u{7f}",
    ];

    /// The input that encodes the files as written: `split | snapshot | journal`.
    #[must_use]
    pub fn seeds() -> Vec<Vec<u8>> {
        let history = Self::history();
        vec![Self::encode(&history.snapshot, &history.journal)]
    }

    /// Recovers from the damaged files and checks what recovery yields.
    #[must_use]
    pub fn check(input: &[u8]) -> u64 {
        let (snapshot, journal) = Self::decode(input);
        let disk = MemDisk::default();
        if !snapshot.is_empty() {
            disk.files.borrow_mut().insert(FileName::Snapshot, snapshot.to_vec());
        }
        disk.files.borrow_mut().insert(FileName::Journal, journal.to_vec());

        let Ok((mut recovered, recovery)) = Journal::open(disk.clone()) else { return 1 };
        let states = &Self::history().states;
        let state = states.iter().position(|state| state == recovered.replica());
        assert!(state.is_some(), "recovered a library that never existed: {recovery:?}");

        let op = Op::AddFolder { name: "Recovered".to_owned() };
        if recovered.append(std::slice::from_ref(&op)).is_err() {
            return 2;
        }
        let expected = recovered.replica().clone();
        drop(recovered);
        let (reopened, _) = Journal::open(disk).expect("files written after recovery are readable");
        assert!(reopened.replica() == &expected, "a write after recovery was lost");
        10 + u64::try_from(state.unwrap_or(0)).unwrap_or(0)
    }

    fn encode(snapshot: &[u8], journal: &[u8]) -> Vec<u8> {
        let split = u32::try_from(snapshot.len()).expect("the seed snapshot is small");
        let mut input = split.to_le_bytes().to_vec();
        input.extend_from_slice(snapshot);
        input.extend_from_slice(journal);
        input
    }

    fn decode(input: &[u8]) -> (&[u8], &[u8]) {
        let Some((header, rest)) = input.split_first_chunk::<SPLIT_BYTES>() else {
            return (&[], input);
        };
        let split = usize::try_from(u32::from_le_bytes(*header)).unwrap_or(usize::MAX);
        rest.split_at(split.min(rest.len()))
    }

    /// Journals a fixed history once per process.
    fn history() -> &'static History {
        static HISTORY: OnceLock<History> = OnceLock::new();
        HISTORY.get_or_init(Self::record_history)
    }

    fn record_history() -> History {
        let disk = MemDisk::default();
        let (mut journal, _) = Journal::open(disk.clone()).expect("an empty disk opens");
        let mut engine = Engine::new(Library::default(), 0, NOW);
        let mut states = vec![Library::default()];
        let mut record = |journal: &mut Journal<MemDisk>, ops: &[Op]| {
            for op in ops {
                journal.append(std::slice::from_ref(op)).expect("memory never fails");
                states.push(journal.replica().clone());
            }
        };

        let ops =
            engine.command(Command::AddFolder("Reading".to_owned()), NOW).expect("new folder");
        record(&mut journal, &ops);
        let folder = engine.library().find_folder("Reading");
        let feeds = [
            include_str!("../../e2e/fixtures/rss.xml"),
            include_str!("../../e2e/fixtures/atom.xml"),
        ];
        for (index, body) in feeds.iter().enumerate() {
            let url = format!("{FEED_URL}/{index}");
            let kind = SourceKind::Feed { url: url.clone() };
            let feed = FetchedFeed::ingest(&kind, &url, body.as_bytes()).expect("fixtures ingest");
            let add = Command::AddSource { kind, folder, name: None };
            record(&mut journal, &engine.command(add, NOW).expect("new source"));
            let mut fetcher = Canned { result: Ok(feed), pending: None };
            for _ in 0..2 {
                record(&mut journal, &engine.pump(&mut fetcher, NOW));
            }
            assert_eq!(engine.fetches_inflight(), 0, "the canned fetch was not merged");
            if index == 0 {
                journal.compact().expect("memory never fails");
            }
        }
        let entries = engine.library().entries_in(View::All, NOW);
        for (index, id) in entries.iter().enumerate() {
            let command = if index % 2 == 0 {
                Command::SetRead(*id, true)
            } else {
                Command::SetStarred(*id, true)
            };
            record(&mut journal, &engine.command(command, NOW).expect("entry exists"));
        }
        assert!(journal.replica() == engine.library(), "the journal diverged while recording");
        let files = disk.files.borrow();
        History {
            snapshot: files.get(&FileName::Snapshot).cloned().unwrap_or_default(),
            journal: files.get(&FileName::Journal).cloned().unwrap_or_default(),
            states,
        }
    }
}
