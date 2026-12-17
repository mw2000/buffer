//! Write-ahead journal with snapshot compaction.
//!
//! On disk:
//!
//! * `library.snapshot`: `"BUFSNAP2" | seq u64 | len u64 | crc32 u32 | json`,
//!   the whole library as of op `seq`, where the CRC covers `seq`, `len`,
//!   and the payload. Written only with `replace`. Earlier builds wrote
//!   `"BUFSNAP1"`, checksumming only the payload; those still load.
//! * `library.journal`: a sequence of records
//!   `magic u32 | len u32 | seq u64 | crc32 u32 | json op`, where the CRC
//!   covers `len`, `seq`, and the payload.
//!
//! Recovery loads the snapshot, then replays journal records with `seq`
//! greater than the snapshot's, stopping at the first torn or corrupt record
//! (the tail of an interrupted append) and cutting it off.
//!
//! The journal keeps its own replica of the library by applying every op it
//! persists. Compaction serialises that replica, so the UI thread never pays
//! for it, and a failed write is healed by compacting rather than by trying to
//! patch a journal of unknown content.

use buffer_library::{Library, LibraryData, Op};
use buffer_model::{
    JOURNAL_BATCH_MAX, JOURNAL_COMPACT_BYTES, JOURNAL_RECORD_BYTES_MAX, SNAPSHOT_BYTES_MAX,
};

use crate::{
    Metrics,
    disk::{Disk, DiskError, FileName},
};

const RECORD_MAGIC: u32 = 0x4255_464A; // "BUFJ"
const RECORD_HEADER_BYTES: usize = 4 + 4 + 8 + 4;
const SNAPSHOT_MAGIC: &[u8; 8] = b"BUFSNAP2";
/// The first format, whose CRC left `seq` unprotected: a flipped bit there
/// silently skipped journaled ops. Read, never written.
const SNAPSHOT_MAGIC_V1: &[u8; 8] = b"BUFSNAP1";
const SNAPSHOT_HEADER_BYTES: usize = 8 + 8 + 8 + 4;

/// The on-disk encoding of journal records and snapshots.
#[derive(Clone, Copy, Debug)]
pub struct JournalFormat;

/// A journal failure.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum JournalError {
    /// The disk failed; nothing is lost from memory, and the next append
    /// retries by compacting.
    #[error("storage failed: {0}")]
    Disk(#[from] DiskError),
    /// A checksummed file is internally inconsistent. Never caused by a crash.
    #[error("library file is corrupt: {0}")]
    Corrupt(String),
}

/// What recovery found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovery {
    /// Seq of the snapshot, zero if there was none.
    pub snapshot_seq: u64,
    /// Seq of the last op recovered.
    pub last_seq: u64,
    /// Journal records replayed on top of the snapshot.
    pub replayed: usize,
    /// Bytes of torn tail that were cut off.
    pub torn_bytes: usize,
}

/// The durable side of the library.
#[derive(Debug)]
pub struct Journal<D: Disk> {
    disk: D,
    replica: Library,
    /// Seq of the last op appended to the replica.
    last_seq: u64,
    /// Seq of the last op known to be durable.
    durable_seq: u64,
    file_bytes: u64,
    /// The journal file may not match the replica; compact before appending.
    needs_compaction: bool,
}

impl<D: Disk> Journal<D> {
    /// Recovers the library from disk, cutting off a torn journal tail.
    ///
    /// # Errors
    ///
    /// Fails if the disk fails, or if a checksummed file is inconsistent.
    pub fn open(mut disk: D) -> Result<(Self, Recovery), JournalError> {
        let (mut replica, snapshot_seq) = match disk.read(FileName::Snapshot)? {
            Some(bytes) => JournalFormat::decode_snapshot(&bytes)?,
            None => (Library::default(), 0),
        };
        let journal = disk.read(FileName::Journal)?.unwrap_or_default();

        let mut offset = 0;
        let mut last_seq = snapshot_seq;
        let mut replayed = 0;
        while let Some((seq, op, size)) = JournalFormat::decode_record(&journal[offset..])? {
            offset += size;
            if seq <= snapshot_seq {
                continue; // Already folded into the snapshot.
            }
            if seq != last_seq + 1 {
                return Err(JournalError::Corrupt(format!(
                    "expected op {}, found {seq}",
                    last_seq + 1
                )));
            }
            replica.apply(&op).map_err(|error| {
                JournalError::Corrupt(format!("op {seq} does not apply: {error}"))
            })?;
            last_seq = seq;
            replayed += 1;
        }
        let torn_bytes = journal.len() - offset;
        if torn_bytes > 0 {
            disk.replace(FileName::Journal, &journal[..offset])?;
        }
        replica.assert_invariants();

        let recovery = Recovery { snapshot_seq, last_seq, replayed, torn_bytes };
        tracing::info!(?recovery, sources = replica.source_count(), "library recovered");
        let journal = Self {
            disk,
            replica,
            last_seq,
            durable_seq: last_seq,
            file_bytes: u64::try_from(offset).unwrap_or(u64::MAX),
            needs_compaction: false,
        };
        Ok((journal, recovery))
    }

    /// The library as of the last appended op.
    #[must_use]
    pub fn replica(&self) -> &Library {
        &self.replica
    }

    /// Seq of the last appended op.
    #[must_use]
    pub fn last_seq(&self) -> u64 {
        self.last_seq
    }

    /// Seq of the last op known to be durable.
    #[must_use]
    pub fn durable_seq(&self) -> u64 {
        self.durable_seq
    }

    /// Persists ops that already applied to the live library.
    ///
    /// On `Ok`, every op appended so far is durable. On `Err`, the ops are
    /// kept in memory and become durable with the next successful append.
    ///
    /// # Errors
    ///
    /// Fails if the disk fails.
    #[tracing::instrument(
        name = "journal.append",
        level = "debug",
        skip_all,
        fields(ops = ops.len()),
    )]
    pub fn append(&mut self, ops: &[Op]) -> Result<(), JournalError> {
        assert!(ops.len() <= JOURNAL_BATCH_MAX, "batch of {} ops", ops.len());
        let mut records = Vec::new();
        for op in ops {
            self.replica.apply(op).expect("the journal receives only ops that applied");
            self.last_seq += 1;
            JournalFormat::encode_record(&mut records, self.last_seq, op);
        }
        if self.needs_compaction || self.file_bytes >= JOURNAL_COMPACT_BYTES {
            return self.compact();
        }
        if records.is_empty() {
            return Ok(());
        }
        let written = self
            .disk
            .append(FileName::Journal, &records)
            .and_then(|()| self.disk.sync(FileName::Journal));
        if let Err(error) = written {
            self.needs_compaction = true;
            return Err(error.into());
        }
        self.file_bytes += u64::try_from(records.len()).unwrap_or(u64::MAX);
        self.durable_seq = self.last_seq;
        Metrics::get().journal_bytes.add(u64::try_from(records.len()).unwrap_or(0), &[]);
        Ok(())
    }

    /// Rewrites the snapshot from the replica and empties the journal.
    ///
    /// # Errors
    ///
    /// Fails if the disk fails; the next append compacts again.
    #[tracing::instrument(
        name = "journal.compact",
        level = "info",
        skip_all,
        fields(seq = self.last_seq),
    )]
    pub fn compact(&mut self) -> Result<(), JournalError> {
        let snapshot = JournalFormat::encode_snapshot(&self.replica, self.last_seq);
        let result = self
            .disk
            .replace(FileName::Snapshot, &snapshot)
            .inspect(|()| self.durable_seq = self.last_seq)
            .and_then(|()| self.disk.replace(FileName::Journal, &[]));
        if let Err(error) = result {
            self.needs_compaction = true;
            return Err(error.into());
        }
        self.needs_compaction = false;
        self.file_bytes = 0;
        Metrics::get().compactions.add(1, &[]);
        Ok(())
    }
}

impl JournalFormat {
    fn encode_record(out: &mut Vec<u8>, seq: u64, op: &Op) {
        let payload = serde_json::to_vec(op).expect("ops always serialise");
        assert!(payload.len() <= JOURNAL_RECORD_BYTES_MAX, "op of {} bytes", payload.len());
        let len = u32::try_from(payload.len()).expect("bounded by JOURNAL_RECORD_BYTES_MAX");
        let mut hasher = crc32fast::Hasher::new();
        hasher.update(&len.to_le_bytes());
        hasher.update(&seq.to_le_bytes());
        hasher.update(&payload);
        out.extend_from_slice(&RECORD_MAGIC.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&seq.to_le_bytes());
        out.extend_from_slice(&hasher.finalize().to_le_bytes());
        out.extend_from_slice(&payload);
    }

    /// Decodes the record at the start of `bytes`. `Ok(None)` means the end of
    /// the valid journal: no bytes left, or a torn record.
    fn decode_record(bytes: &[u8]) -> Result<Option<(u64, Op, usize)>, JournalError> {
        let Some(header) = bytes.get(..RECORD_HEADER_BYTES) else {
            return Ok(None);
        };
        let magic = u32::from_le_bytes(Self::word(header, 0));
        let len_bytes = Self::word(header, 4);
        let len = usize::try_from(u32::from_le_bytes(len_bytes)).unwrap_or(usize::MAX);
        let seq_bytes = Self::double_word(header, 8);
        let crc = u32::from_le_bytes(Self::word(header, 16));
        if magic != RECORD_MAGIC || len > JOURNAL_RECORD_BYTES_MAX {
            return Ok(None);
        }
        let Some(payload) = bytes.get(RECORD_HEADER_BYTES..RECORD_HEADER_BYTES + len) else {
            return Ok(None);
        };
        let mut hasher = crc32fast::Hasher::new();
        hasher.update(&len_bytes);
        hasher.update(&seq_bytes);
        hasher.update(payload);
        if hasher.finalize() != crc {
            return Ok(None);
        }
        // A record with a valid checksum that does not decode is not a torn write.
        let op = serde_json::from_slice(payload)
            .map_err(|error| JournalError::Corrupt(format!("undecodable op: {error}")))?;
        Ok(Some((u64::from_le_bytes(seq_bytes), op, RECORD_HEADER_BYTES + len)))
    }

    fn encode_snapshot(library: &Library, seq: u64) -> Vec<u8> {
        let payload = serde_json::to_vec(&library.to_data()).expect("libraries always serialise");
        assert!(payload.len() <= SNAPSHOT_BYTES_MAX, "snapshot of {} bytes", payload.len());
        let seq_bytes = seq.to_le_bytes();
        let len_bytes = u64::try_from(payload.len()).unwrap_or(u64::MAX).to_le_bytes();
        let mut out = Vec::with_capacity(SNAPSHOT_HEADER_BYTES + payload.len());
        out.extend_from_slice(SNAPSHOT_MAGIC);
        out.extend_from_slice(&seq_bytes);
        out.extend_from_slice(&len_bytes);
        out.extend_from_slice(&Self::snapshot_crc(seq_bytes, len_bytes, &payload).to_le_bytes());
        out.extend_from_slice(&payload);
        out
    }

    fn decode_snapshot(bytes: &[u8]) -> Result<(Library, u64), JournalError> {
        let corrupt = |reason: &str| JournalError::Corrupt(format!("snapshot {reason}"));
        let header = bytes.get(..SNAPSHOT_HEADER_BYTES).ok_or_else(|| corrupt("is truncated"))?;
        let is_v1 = &header[..8] == SNAPSHOT_MAGIC_V1;
        if &header[..8] != SNAPSHOT_MAGIC && !is_v1 {
            return Err(corrupt("has the wrong magic"));
        }
        let (seq_bytes, len_bytes) = (Self::double_word(header, 8), Self::double_word(header, 16));
        let seq = u64::from_le_bytes(seq_bytes);
        let len = usize::try_from(u64::from_le_bytes(len_bytes)).unwrap_or(usize::MAX);
        let crc = u32::from_le_bytes(Self::word(header, 24));
        let payload = bytes
            .get(SNAPSHOT_HEADER_BYTES..)
            .filter(|payload| payload.len() == len && len <= SNAPSHOT_BYTES_MAX)
            .ok_or_else(|| corrupt("has the wrong length"))?;
        let expected = if is_v1 {
            crc32fast::hash(payload)
        } else {
            Self::snapshot_crc(seq_bytes, len_bytes, payload)
        };
        if crc != expected {
            return Err(corrupt("fails its checksum"));
        }
        let data: LibraryData = serde_json::from_slice(payload)
            .map_err(|error| JournalError::Corrupt(format!("undecodable snapshot: {error}")))?;
        let library = Library::from_data(data).map_err(JournalError::Corrupt)?;
        Ok((library, seq))
    }

    fn snapshot_crc(seq: [u8; 8], len: [u8; 8], payload: &[u8]) -> u32 {
        let mut hasher = crc32fast::Hasher::new();
        hasher.update(&seq);
        hasher.update(&len);
        hasher.update(payload);
        hasher.finalize()
    }

    fn word(bytes: &[u8], at: usize) -> [u8; 4] {
        bytes[at..at + 4].try_into().expect("slice of four bytes")
    }

    fn double_word(bytes: &[u8], at: usize) -> [u8; 8] {
        bytes[at..at + 8].try_into().expect("slice of eight bytes")
    }
}
