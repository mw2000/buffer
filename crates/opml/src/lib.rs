#![doc = include_str!("../README.md")]

mod opml;
pub use opml::{Opml, OpmlError, OpmlFeed, OpmlImport};
