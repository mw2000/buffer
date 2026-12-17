#![doc = include_str!("../README.md")]

mod journal;
pub use journal::{History, JournalTarget, MemDisk};

mod mutate;
pub use mutate::{INPUT_BYTES_MAX, Mutator};

mod runner;
pub use runner::{Args, Outcome, USAGE};

mod targets;
pub use targets::{Canned, FEED_URL, NOW, TARGETS, Target, Targets};
