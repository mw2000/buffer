#![doc = include_str!("../README.md")]

mod discovery;
pub use discovery::{Discovery, InputError};

mod feed;
pub use feed::{FetchedEntry, FetchedFeed, HnMeta, IngestError};

mod html;
pub use html::{Frame, HtmlConverter, ListState, OpenSpan};
