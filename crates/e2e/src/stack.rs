//! The app's core stack without a window: the engine, the real HTTP
//! fetcher, and the journal on real files, pumped the way the reader pumps.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use buffer_engine::{Command, Engine};
use buffer_io::{FsDisk, HttpFetcher};
use buffer_library::{Library, Op, OpError};
use buffer_model::Timestamp;
use buffer_storage::{Journal, Recovery};

/// Longest a scenario waits for its fetches to finish.
pub const SETTLE_TIMEOUT: Duration = Duration::from_secs(30);
/// Longest one wait for a fetch completion before pumping again.
const WAKE_WAIT: Duration = Duration::from_millis(100);
/// A fixed engine seed, so jitter is the same on every run.
const SEED: u64 = 0x00E2_E5EE_D000_0001;

/// A running stack on a data directory.
pub struct Stack {
    /// The engine on the recovered library.
    pub engine: Engine,
    fetcher: HttpFetcher,
    wake: flume::Receiver<()>,
    /// The journal on real files.
    pub journal: Journal<FsDisk>,
}

impl Stack {
    /// Recovers the library in `dir`, as the app does at launch.
    ///
    /// # Errors
    ///
    /// Fails if the library cannot be recovered or the fetcher cannot start.
    pub fn open(dir: &Path) -> Result<(Self, Recovery), String> {
        let (journal, recovery) = Self::open_journal(dir)?;
        let engine = Engine::new(journal.replica().clone(), SEED, Self::now());
        let (wake_sender, wake) = flume::bounded::<()>(1);
        let fetcher = HttpFetcher::start(&wake_sender).map_err(|error| error.to_string())?;
        Ok((Self { engine, fetcher, wake, journal }, recovery))
    }

    /// The live library.
    #[must_use]
    pub fn library(&self) -> &Library {
        self.engine.library()
    }

    /// Runs a user command and journals what it changed.
    ///
    /// # Errors
    ///
    /// Returns the engine's rejection, which changed nothing.
    pub fn command(&mut self, command: Command) -> Result<(), OpError> {
        let ops = self.engine.command(command, Self::now())?;
        self.persist(&ops);
        Ok(())
    }

    /// Pumps until no fetch is in flight, journaling every change.
    ///
    /// # Errors
    ///
    /// Fails if fetches are still in flight after `SETTLE_TIMEOUT`.
    pub fn settle(&mut self) -> Result<(), String> {
        let deadline = Instant::now() + SETTLE_TIMEOUT;
        loop {
            let ops = self.engine.pump(&mut self.fetcher, Self::now());
            self.persist(&ops);
            if self.engine.fetches_inflight() == 0 {
                return Ok(());
            }
            if Instant::now() > deadline {
                return Err(format!("{} fetches still in flight", self.engine.fetches_inflight()));
            }
            let _ = self.wake.recv_timeout(WAKE_WAIT);
        }
    }

    fn persist(&mut self, ops: &[Op]) {
        if let Err(error) = self.journal.append(ops) {
            panic!("journal append failed: {error}");
        }
        assert_eq!(self.journal.replica(), self.engine.library(), "replica diverged");
    }
    /// Opens the journal in `dir` without starting anything.
    ///
    /// # Errors
    ///
    /// Fails if the files cannot be opened or recovered.
    pub fn open_journal(dir: &Path) -> Result<(Journal<FsDisk>, Recovery), String> {
        let disk = FsDisk::open(dir.to_path_buf()).map_err(|error| error.to_string())?;
        Journal::open(disk).map_err(|error| error.to_string())
    }

    /// The wall clock. The engine only needs it monotonic within one scenario.
    #[must_use]
    pub fn now() -> Timestamp {
        let millis =
            SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis());
        Timestamp(u64::try_from(millis).unwrap_or(u64::MAX))
    }

    /// A fresh, empty data directory under the system temp directory.
    ///
    /// # Errors
    ///
    /// Fails if the directory cannot be cleared or created.
    pub fn scratch_dir(name: &str) -> Result<PathBuf, String> {
        let dir = std::env::temp_dir().join(format!("buffer-e2e-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
        Ok(dir)
    }
}
