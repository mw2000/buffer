//! The storage port.
//!
//! Two files, two operations each. The contract is written down here because
//! the simulator's fault model implements exactly this contract, and the
//! journal is only correct with respect to it.

/// The two files of a library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileName {
    /// The latest compacted library.
    Snapshot,
    /// Ops applied since the snapshot.
    Journal,
}

impl FileName {
    /// The file's name on disk.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Snapshot => "library.snapshot",
            Self::Journal => "library.journal",
        }
    }
}

/// A failed storage operation.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{file}: {message}")]
pub struct DiskError {
    /// Which file.
    pub file: &'static str,
    /// What went wrong.
    pub message: String,
}

/// Durable storage, as the journal needs it.
///
/// * `read` returns the file's current content, or `None` if it does not exist.
/// * `append` adds bytes to the end of a file. On error, any prefix of the
///   bytes may have been written.
/// * `sync` makes everything appended so far durable. Until then, a crash may
///   keep any prefix of the unsynced bytes.
/// * `replace` atomically and durably swaps in new content: after a crash the
///   file holds either the old or the new content, never a mix.
pub trait Disk {
    /// Reads a whole file.
    ///
    /// # Errors
    ///
    /// Fails if the file exists but cannot be read.
    fn read(&mut self, file: FileName) -> Result<Option<Vec<u8>>, DiskError>;
    /// Appends to a file, creating it if needed.
    ///
    /// # Errors
    ///
    /// Fails if the write fails; any prefix of `bytes` may have been written.
    fn append(&mut self, file: FileName, bytes: &[u8]) -> Result<(), DiskError>;
    /// Makes appended bytes durable.
    ///
    /// # Errors
    ///
    /// Fails if the bytes may not be durable.
    fn sync(&mut self, file: FileName) -> Result<(), DiskError>;
    /// Atomically replaces a file's content.
    ///
    /// # Errors
    ///
    /// Fails if the old content may still be in place.
    fn replace(&mut self, file: FileName, bytes: &[u8]) -> Result<(), DiskError>;
}
