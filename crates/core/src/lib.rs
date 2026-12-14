//! The deterministic, IO-free core of Buffer.
//!
//! Everything that decides *what* the reader does lives here; everything that
//! *does IO* lives behind a port that the caller injects:
//!
//! | Concern    | Port                      | App adapter               | Simulator adapter        |
//! |------------|---------------------------|---------------------------|--------------------------|
//! | Time       | [`time::Clock`]           | system clock              | manually advanced clock  |
//! | Network    | [`engine::Fetcher`]       | HTTP worker threads       | synthetic web with faults |
//! | Storage    | [`disk::Disk`]            | files with fsync + rename | in-memory disk with crashes |
//! | Randomness | [`prng::Prng`] (a seed)   | seeded from the wall clock | seeded from `--seed`     |
//!
//! State changes are expressed as [`library::Op`]s. The live [`library::Library`]
//! and the on-disk [`journal::Journal`] both fold the same ops, which is what
//! lets the simulator check that a crash never loses an acknowledged change.

pub mod article;
pub mod disk;
pub mod engine;
pub mod hash;
pub mod html;
pub mod ingest;
pub mod journal;
pub mod library;
pub mod limits;
pub mod metrics;
pub mod opml;
pub mod prng;
pub mod scheduler;
pub mod source;
pub mod text;
pub mod time;
