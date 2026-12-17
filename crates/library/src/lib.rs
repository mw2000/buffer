#![doc = include_str!("../README.md")]

mod library;
pub use library::{
    Entry, EntryId, FetchFailure, Folder, FolderId, Library, LibraryData, Op, OpError, Source,
    SourceId, TODAY_WINDOW, View,
};
