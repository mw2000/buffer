//! The storage adapter: [`Disk`] on real files, and the thread that owns the
//! journal so that `fsync` never runs on the UI thread.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use buffer_library::Op;
use buffer_model::{JOURNAL_BATCH_MAX, JOURNAL_QUEUE_MAX};
use buffer_storage::{Disk, DiskError, FileName, Journal};

/// [`Disk`] backed by two files in one directory.
#[derive(Debug)]
pub struct FsDisk {
    dir: PathBuf,
    /// The journal, open for appending, once it has been appended to.
    journal: Option<File>,
}

impl FsDisk {
    /// The library files in `dir`, which is created if missing.
    ///
    /// # Errors
    ///
    /// Fails if `dir` cannot be created.
    pub fn open(dir: PathBuf) -> std::io::Result<Self> {
        fs::create_dir_all(&dir)?;
        Ok(Self { dir, journal: None })
    }

    fn path(&self, file: FileName) -> PathBuf {
        self.dir.join(file.as_str())
    }

    fn journal_file(&mut self) -> std::io::Result<&mut File> {
        if self.journal.is_none() {
            let path = self.path(FileName::Journal);
            self.journal = Some(OpenOptions::new().create(true).append(true).open(path)?);
        }
        Ok(self.journal.as_mut().expect("opened above"))
    }
}

impl Disk for FsDisk {
    fn read(&mut self, file: FileName) -> Result<Option<Vec<u8>>, DiskError> {
        match fs::read(self.path(file)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(Self::disk_error(file, &error)),
        }
    }

    fn append(&mut self, file: FileName, bytes: &[u8]) -> Result<(), DiskError> {
        assert_eq!(file, FileName::Journal, "only the journal is appended to");
        self.journal_file().and_then(|journal| journal.write_all(bytes)).map_err(|error| {
            self.journal = None; // Reopen at the true end of file next time.
            Self::disk_error(file, &error)
        })
    }

    fn sync(&mut self, file: FileName) -> Result<(), DiskError> {
        assert_eq!(file, FileName::Journal, "only the journal is appended to");
        self.journal_file()
            .and_then(|journal| journal.sync_data())
            .map_err(|error| Self::disk_error(file, &error))
    }

    /// Write a temporary file, fsync it, rename it over the target, and fsync
    /// the directory so the rename itself is durable.
    fn replace(&mut self, file: FileName, bytes: &[u8]) -> Result<(), DiskError> {
        if file == FileName::Journal {
            self.journal = None;
        }
        let target = self.path(file);
        let temporary = target.with_extension("tmp");
        Self::write_durably(&temporary, bytes)
            .and_then(|()| fs::rename(&temporary, &target))
            .and_then(|()| Self::sync_dir(&self.dir))
            .map_err(|error| Self::disk_error(file, &error))
    }
}

/// The persistence thread. The UI hands it ops that already applied to the
/// live library; it journals them in order.
#[derive(Debug)]
pub struct Persistence {
    sender: Option<flume::Sender<Vec<Op>>>,
    thread: Option<JoinHandle<()>>,
}

impl Persistence {
    /// Moves the journal onto its own thread.
    ///
    /// # Errors
    ///
    /// Fails if the thread cannot be spawned.
    pub fn start(journal: Journal<FsDisk>) -> std::io::Result<Self> {
        let (sender, receiver) = flume::bounded::<Vec<Op>>(JOURNAL_QUEUE_MAX);
        let thread = std::thread::Builder::new()
            .name("persistence".to_owned())
            .spawn(move || Self::run(journal, &receiver))?;
        Ok(Self { sender: Some(sender), thread: Some(thread) })
    }

    /// Queues ops for journaling. Returns at once unless the queue is full.
    pub fn persist(&self, ops: &[Op]) {
        let Some(sender) = &self.sender else { return };
        for batch in ops.chunks(JOURNAL_BATCH_MAX) {
            if sender.send(batch.to_vec()).is_err() {
                tracing::error!("persistence thread is gone; changes will not be saved");
                return;
            }
        }
    }

    /// Flushes everything queued and stops the thread.
    pub fn shutdown(&mut self) {
        drop(self.sender.take());
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            tracing::error!("persistence thread panicked");
        }
    }
}

impl Drop for Persistence {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl FsDisk {
    fn disk_error(file: FileName, error: &std::io::Error) -> DiskError {
        DiskError { file: file.as_str(), message: error.to_string() }
    }

    fn write_durably(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        let mut file = File::create(path)?;
        file.write_all(bytes)?;
        file.sync_all()
    }

    #[cfg(unix)]
    fn sync_dir(dir: &Path) -> std::io::Result<()> {
        File::open(dir)?.sync_all()
    }

    #[cfg(not(unix))]
    fn sync_dir(_dir: &Path) -> std::io::Result<()> {
        Ok(()) // Windows cannot open directories; rename is durable there.
    }
}

impl Persistence {
    fn run(mut journal: Journal<FsDisk>, receiver: &flume::Receiver<Vec<Op>>) {
        for batch in receiver {
            if let Err(error) = journal.append(&batch) {
                // Not lost: the journal keeps the ops and compacts on the next try.
                tracing::warn!(%error, "journal write failed; will retry");
            }
        }
        if journal.durable_seq() < journal.last_seq()
            && let Err(error) = journal.compact()
        {
            tracing::error!(%error, "could not save the library on exit");
        }
    }
}
