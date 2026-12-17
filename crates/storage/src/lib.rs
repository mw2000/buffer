//! Crash-safe storage for the library: a write-ahead journal with snapshot
//! compaction and recovery, over a [`disk::Disk`] the caller injects.

pub mod disk;
pub mod journal;
mod metrics;
