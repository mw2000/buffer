//! The real adapters behind the core's ports: the wall clock, HTTP fetch and
//! image workers, files with `fsync`, the persistence thread, and telemetry.

pub mod clock;
pub mod fetcher;
pub mod images;
pub mod storage;
pub mod telemetry;
