//! Every bound in the system, in one place.
//!
//! Nothing in Buffer grows without limit: each queue, buffer, collection, and
//! retry loop is capped by a constant below. When a limit is hit, the input is
//! truncated or rejected explicitly; it is never silently allowed to grow.

use core::time::Duration;

/// Maximum number of sources (feeds) in the library.
pub const SOURCES_MAX: usize = 256;

/// Maximum number of entries retained per source. Older entries are pruned,
/// starred ones last.
pub const ENTRIES_PER_SOURCE_MAX: usize = 200;

/// Maximum number of entries in the whole library.
pub const ENTRIES_MAX: usize = SOURCES_MAX * ENTRIES_PER_SOURCE_MAX;

/// Maximum size of a fetched feed document. Larger responses are rejected.
pub const FEED_BYTES_MAX: usize = 8 * 1024 * 1024;

/// Maximum number of items read from a single feed document.
pub const FEED_ITEMS_MAX: usize = 100;

/// Maximum length of a title, author, or source name, in bytes.
pub const TITLE_BYTES_MAX: usize = 400;

/// Maximum length of any URL we store, in bytes.
pub const URL_BYTES_MAX: usize = 2048;

/// Maximum length of an entry's guid, in bytes.
pub const GUID_BYTES_MAX: usize = 1024;

/// Maximum length of a stored error message, in bytes.
pub const ERROR_BYTES_MAX: usize = 240;

/// Maximum length of the list-view preview of an entry, in bytes.
pub const SUMMARY_BYTES_MAX: usize = 240;

/// Maximum number of blocks (paragraphs, headings, ...) in one article.
pub const ARTICLE_BLOCKS_MAX: usize = 1_500;

/// Maximum amount of text in one article, in bytes.
pub const ARTICLE_TEXT_BYTES_MAX: usize = 96 * 1024;

/// Maximum number of styled spans (links, emphasis) in one block.
pub const BLOCK_SPANS_MAX: usize = 256;

/// Maximum HTML element nesting that contributes structure. Deeper elements
/// still contribute their text, flattened into the enclosing block.
pub const HTML_DEPTH_MAX: usize = 48;

/// Maximum nesting of lists and block quotes that is rendered as indentation.
pub const INDENT_DEPTH_MAX: u8 = 6;

/// Maximum number of concurrent fetches.
pub const FETCH_INFLIGHT_MAX: usize = 4;

/// Hard deadline for a single fetch, including reading the body.
pub const FETCH_TIMEOUT: Duration = Duration::from_secs(20);

/// Maximum number of HTTP redirects followed per fetch.
pub const FETCH_REDIRECTS_MAX: u32 = 5;

/// Consecutive failures after which backoff stops growing.
pub const FETCH_FAILURES_MAX: u32 = 8;

/// First retry delay after a failed fetch; doubles per consecutive failure.
pub const BACKOFF_BASE: Duration = Duration::from_secs(30);

/// Upper bound of the retry delay.
pub const BACKOFF_MAX: Duration = Duration::from_secs(60 * 60);

/// How often a blog-like source is refreshed.
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(30 * 60);

/// How often Hacker News is refreshed; it moves faster than blogs.
pub const REFRESH_INTERVAL_HN: Duration = Duration::from_secs(10 * 60);

/// Maximum number of fetch responses handled per engine pump, so one burst of
/// completions cannot monopolise the UI thread.
pub const RESPONSES_PER_PUMP_MAX: usize = FETCH_INFLIGHT_MAX;

/// Maximum size of one journal record, in bytes.
pub const JOURNAL_RECORD_BYTES_MAX: usize = 32 * 1024 * 1024;

/// Journal size that triggers compaction into a snapshot.
pub const JOURNAL_COMPACT_BYTES: u64 = 16 * 1024 * 1024;

/// Maximum size of a snapshot file. Must hold a full library.
pub const SNAPSHOT_BYTES_MAX: usize = 512 * 1024 * 1024;

/// Maximum number of ops handed to the journal in one batch.
pub const JOURNAL_BATCH_MAX: usize = 64;

/// Maximum number of op batches queued for the persistence thread. Sending
/// to a full queue blocks: backpressure only when the disk is far behind.
pub const JOURNAL_QUEUE_MAX: usize = 1024;

/// Maximum size of an OPML document we will import.
pub const OPML_BYTES_MAX: usize = 2 * 1024 * 1024;

/// Maximum length of text typed into the add-source bar, in bytes.
pub const INPUT_BYTES_MAX: usize = 2048;

/// Maximum number of concurrent image downloads (favicons and article
/// images). Separate from feed fetches so pictures never delay feeds.
pub const IMAGE_FETCH_INFLIGHT_MAX: usize = 2;

/// Maximum number of image downloads waiting for a worker. Loads beyond this
/// wait asynchronously for room; they never block a thread.
pub const IMAGE_QUEUE_MAX: usize = 64;

/// Maximum size of one downloaded image. Larger images are not shown.
pub const IMAGE_BYTES_MAX: usize = 4 * 1024 * 1024;

/// Maximum number of images shown inline in one article; later ones are
/// shown as links. Bounds the per-article image cache.
pub const ARTICLE_IMAGES_MAX: usize = 32;

/// Maximum number of folders in the library. Folders hold feeds and do not
/// nest, as in `NetNewsWire`.
pub const FOLDERS_MAX: usize = 64;

/// Maximum outline nesting read from an OPML document. Feeds nested deeper
/// are still imported, into their outermost folder.
pub const OPML_DEPTH_MAX: usize = 16;
