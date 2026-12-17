//! What each target feeds its input to, and the invariants it checks.
//!
//! A check panics when an invariant fails (the core's own assertions count)
//! and otherwise returns the *shape* of the outcome, such as which error or
//! how many entries. The fuzzer keeps inputs whose shape it has not seen.

use std::collections::HashSet;

use buffer_engine::{Command, Engine, FetchError, FetchRequest, FetchResponse, Fetcher};
use buffer_ingest::{Discovery, FetchedFeed, HtmlConverter, IngestError};
use buffer_library::{Library, View};
use buffer_model::{
    ARTICLE_BLOCKS_MAX, ENTRIES_PER_SOURCE_MAX, FEED_ITEMS_MAX, GUID_BYTES_MAX, SOURCES_MAX,
    SUMMARY_BYTES_MAX, SourceKind, Timestamp, URL_BYTES_MAX,
};
use url::Url;

use crate::JournalTarget;

/// The checks of the parser targets, and their seed corpora.
#[derive(Clone, Copy, Debug)]
pub struct Targets;

/// Where fuzzed feeds claim to come from; relative links resolve against it.
pub const FEED_URL: &str = "https://fuzz.example/feed";
/// The time every fuzzed fetch happens at.
pub const NOW: Timestamp = Timestamp(1_765_000_000_000);
/// How long a plain line [`Targets::check_html`] asks for.
const PLAIN_LINE_BYTES: usize = 240;

/// A fuzz target.
#[derive(Debug)]
pub struct Target {
    /// What `--target` calls it.
    pub name: &'static str,
    /// Valid inputs to start mutating from.
    pub seeds: fn() -> Vec<Vec<u8>>,
    /// Tokens worth splicing into inputs.
    pub dictionary: &'static [&'static str],
    /// Runs one input; panics if an invariant fails.
    pub check: fn(&[u8]) -> u64,
}

/// Every target, in the order they report.
pub const TARGETS: &[Target] = &[
    Target {
        name: "feed",
        seeds: Targets::feed_seeds,
        dictionary: FEED_TOKENS,
        check: Targets::check_feed,
    },
    Target {
        name: "opml",
        seeds: Targets::opml_seeds,
        dictionary: OPML_TOKENS,
        check: Targets::check_opml,
    },
    Target {
        name: "html",
        seeds: Targets::html_seeds,
        dictionary: HTML_TOKENS,
        check: Targets::check_html,
    },
    Target {
        name: "discovery",
        seeds: Targets::discovery_seeds,
        dictionary: DISCOVERY_TOKENS,
        check: Targets::check_discovery,
    },
    Target {
        name: "journal",
        seeds: JournalTarget::seeds,
        dictionary: JournalTarget::TOKENS,
        check: JournalTarget::check,
    },
];

const FEED_TOKENS: &[&str] = &[
    "<item>",
    "</item>",
    "<entry>",
    "</entry>",
    "<title>",
    "</title>",
    "<title/>",
    "<guid>",
    "</guid>",
    "<link>",
    "<link href=\"/x\"/>",
    "<description><![CDATA[",
    "]]></description>",
    "<content type=\"html\">",
    "</content>",
    "<pubDate>Tue, 08 Dec 2026 09:00:00 GMT</pubDate>",
    "<updated>2026-12-09T09:00:00Z</updated>",
    "&lt;p&gt;",
    "&amp;",
    "&#x0;",
    "\"items\": [",
    "{\"id\": \"x\", \"title\": \"\"}",
    "<generator>substack</generator>",
    "Points: 12",
    "# Comments: 3",
    "news.ycombinator.com/item?id=1",
];

const OPML_TOKENS: &[&str] = &[
    "<outline text=\"F\">",
    "</outline>",
    "<outline type=\"rss\" xmlUrl=\"https://a.example/f\"/>",
    "xmlUrl=\"",
    "xmlUrl=\"substack.com\"",
    "xmlUrl=\"https://hnrss.org/frontpage\"",
    "title=\"",
    "<body>",
    "</body>",
    "&amp;",
    "<!--",
    "-->",
    "<![CDATA[x]]>",
    "\" ",
    "<outline>",
];

const HTML_TOKENS: &[&str] = &[
    "<p>",
    "</p>",
    "<div>",
    "<blockquote>",
    "<ul><li>",
    "<ol><li>",
    "</li>",
    "<pre><code>",
    "</code></pre>",
    "<h1>",
    "<h4>",
    "<h6>",
    "<a href=\"/x\">",
    "<a href=\"javascript:x\">",
    "</a>",
    "<img src=\"/i.png\" alt=\"a\">",
    "<img>",
    "<br>",
    "<hr>",
    "<em>",
    "<strong>",
    "<table><tr><td>",
    "<script>",
    "</script>",
    "<style>",
    "&nbsp;",
    "&#128512;",
    "\u{200b}",
    "\u{301}",
    "<svg>",
    "<div><div><div><div><div><div><div><div><div><div><div><div><div><div><div><div>",
];

const DISCOVERY_TOKENS: &[&str] = &[
    "<link rel=\"alternate\" type=\"application/rss+xml\" href=\"",
    "<link rel=\"alternate\" ",
    "type=\"application/atom+xml\" ",
    "type=\"application/feed+json\" ",
    "href=\"/feed\">",
    "href=\"//other.example/feed\">",
    "href=\"javascript:alert(1)\">",
    "\">",
    "<!doctype html>",
    "<html>",
    "<head>",
    "</head>",
    "<base href=\"https://b.example/\">",
    "substack ",
    "@",
    ".",
    "://",
    "http://",
    "https://",
    " ",
];

/// A [`Fetcher`] that answers every request with the same result.
#[derive(Debug)]
pub struct Canned {
    /// The answer to every request.
    pub result: Result<FetchedFeed, FetchError>,
    /// The request not yet answered.
    pub pending: Option<FetchRequest>,
}

impl Fetcher for Canned {
    fn submit(&mut self, request: FetchRequest) {
        assert!(self.pending.is_none(), "one fetch at a time");
        self.pending = Some(request);
    }

    fn poll(&mut self) -> Option<FetchResponse> {
        let request = self.pending.take()?;
        Some(FetchResponse { id: request.id, result: self.result.clone() })
    }
}

impl Targets {
    /// Ingests the input as an ordinary feed and as a Hacker News feed, checks
    /// every bound on the result, and merges it into a library twice.
    fn check_feed(input: &[u8]) -> u64 {
        let kinds = [
            SourceKind::Feed { url: FEED_URL.to_owned() },
            SourceKind::HackerNews { url: "https://hnrss.org/frontpage".to_owned() },
        ];
        let mut shape = 0;
        for kind in kinds {
            shape = shape * 100_000
                + match FetchedFeed::ingest(&kind, FEED_URL, input) {
                    Ok(feed) => {
                        Self::assert_feed(&feed);
                        let blocks: usize =
                            feed.entries.iter().map(|entry| entry.article.blocks.len()).sum();
                        let blocks = u64::try_from(blocks.min(99)).unwrap_or(0);
                        Self::merge_twice(kind, feed) * 100 + blocks + 10
                    }
                    Err(error) => Self::error_shape(&error),
                };
        }
        shape
    }

    fn assert_feed(feed: &FetchedFeed) {
        assert!(feed.entries.len() <= FEED_ITEMS_MAX);
        let mut guids = HashSet::new();
        for entry in &feed.entries {
            assert!(guids.insert(&entry.guid), "duplicate guid {:?}", entry.guid);
            assert!(entry.guid.len() <= GUID_BYTES_MAX);
            Self::assert_line(&entry.title);
            assert!(!entry.title.is_empty(), "empty title");
            if let Some(author) = &entry.author {
                Self::assert_line(author);
                assert!(!author.is_empty(), "empty author");
            }
            Self::assert_line(&entry.summary);
            assert!(entry.summary.len() <= SUMMARY_BYTES_MAX, "summary {}", entry.summary.len());
            assert!(entry.article.blocks.len() <= ARTICLE_BLOCKS_MAX);
            entry.article.assert_valid();
        }
    }

    /// Subscribes an empty library to `kind`, merges `feed`, then merges it
    /// again: the second merge must change nothing the user sees.
    fn merge_twice(kind: SourceKind, feed: FetchedFeed) -> u64 {
        let mut engine = Engine::new(Library::default(), 0, NOW);
        let add = Command::AddSource { kind, folder: None, name: None };
        engine.command(add, NOW).expect("an empty library accepts a source");
        let source = engine.library().sources().next().map(|source| source.id).expect("just added");
        let mut fetcher = Canned { result: Ok(feed), pending: None };
        Self::fetch(&mut engine, &mut fetcher);
        let library = engine.library();
        library.assert_invariants();
        let entries = library.entry_count();
        assert!(entries <= ENTRIES_PER_SOURCE_MAX);
        let unread = library.unread_in(View::All, NOW);

        engine.command(Command::Refresh(Some(source)), NOW).expect("the source exists");
        Self::fetch(&mut engine, &mut fetcher);
        let library = engine.library();
        library.assert_invariants();
        assert_eq!(library.entry_count(), entries, "refetching added entries");
        assert_eq!(library.unread_in(View::All, NOW), unread, "refetching unread entries");
        u64::try_from(entries).unwrap_or(u64::MAX)
    }

    /// Pumps until the one due fetch has been answered and merged.
    fn fetch(engine: &mut Engine, fetcher: &mut Canned) {
        let _ = engine.pump(fetcher, NOW);
        let _ = engine.pump(fetcher, NOW);
        assert_eq!(engine.fetches_inflight(), 0, "the canned fetch was not merged");
    }

    /// Parses the input as OPML, imports it, and checks that exporting the
    /// library lists exactly what it subscribed to.
    fn check_opml(input: &[u8]) -> u64 {
        let import = match buffer_opml::Opml::parse(input) {
            Ok(import) => import,
            Err(buffer_opml::OpmlError::TooLarge(_)) => return 1,
            Err(buffer_opml::OpmlError::Malformed(_)) => return 2,
            Err(buffer_opml::OpmlError::Empty) => return 3,
        };
        assert!(!import.feeds.is_empty() && import.feeds.len() <= SOURCES_MAX);
        let kinds: HashSet<&SourceKind> = import.feeds.iter().map(|feed| &feed.kind).collect();
        assert_eq!(kinds.len(), import.feeds.len(), "duplicate feeds in an import");
        for feed in &import.feeds {
            assert!(feed.kind.feed_url().len() <= URL_BYTES_MAX);
            if let Some(folder) = &feed.folder {
                Self::assert_line(folder);
            }
        }

        let feeds = import.feeds.len();
        let mut engine = Engine::new(Library::default(), 0, NOW);
        let _ = engine.command(Command::Import(import.feeds), NOW);
        let library = engine.library();
        library.assert_invariants();
        assert!(library.source_count() <= feeds);
        if library.source_count() > 0 {
            let exported = buffer_opml::Opml::parse(buffer_opml::Opml::export(library).as_bytes())
                .expect("exports parse");
            let listed: HashSet<SourceKind> =
                exported.feeds.into_iter().map(|feed| feed.kind).collect();
            let subscribed: HashSet<SourceKind> =
                library.sources().map(|source| source.kind.clone()).collect();
            assert_eq!(listed, subscribed, "export does not list the subscriptions");
        }
        10 + u64::try_from(library.source_count().min(100) * 10 + library.folders().count().min(9))
            .unwrap_or(0)
    }

    /// Converts the input as an article body, and as a one-line preview.
    fn check_html(input: &[u8]) -> u64 {
        let html = String::from_utf8_lossy(input);
        let base = Url::parse(FEED_URL).ok();
        let article = HtmlConverter::to_article(&html, base.as_ref());
        assert!(article.blocks.len() <= ARTICLE_BLOCKS_MAX);
        article.assert_valid();
        let line = HtmlConverter::to_plain_line(&html, PLAIN_LINE_BYTES);
        Self::assert_line(&line);
        assert!(line.len() <= PLAIN_LINE_BYTES, "plain line of {} bytes", line.len());
        u64::try_from(article.blocks.len().min(1000)).unwrap_or(0)
    }

    /// Ingests the input as a web page: any feed link found must be a usable
    /// absolute URL. Also parses it as text typed into the Add Feed sheet.
    fn check_discovery(input: &[u8]) -> u64 {
        let kind = SourceKind::Feed { url: FEED_URL.to_owned() };
        let shape = match FetchedFeed::ingest(&kind, "https://fuzz.example/blog/", input) {
            Err(IngestError::FeedLink { url }) => {
                assert!(url.len() <= URL_BYTES_MAX, "discovered URL of {} bytes", url.len());
                let parsed = Url::parse(&url).expect("discovered URLs are absolute");
                assert!(matches!(parsed.scheme(), "http" | "https"), "discovered {url}");
                1
            }
            Ok(_) => 2,
            Err(error) => Self::error_shape(&error),
        };
        let typed = String::from_utf8_lossy(&input[..input.len().min(4096)]);
        let typed_shape = match Discovery::parse_input(&typed) {
            Ok(kind) => {
                let url = kind.feed_url();
                assert!(url.len() <= URL_BYTES_MAX, "typed URL of {} bytes", url.len());
                let parsed = Url::parse(&url).expect("typed feeds have absolute URLs");
                assert!(matches!(parsed.scheme(), "http" | "https"), "typed {url}");
                assert!(!kind.default_title().is_empty(), "no title for {url}");
                10
            }
            Err(_) => 20,
        };
        shape + typed_shape
    }

    fn error_shape(error: &IngestError) -> u64 {
        match error {
            IngestError::TooLarge { .. } => 3,
            IngestError::FeedLink { .. } => 4,
            IngestError::NotAFeed { .. } => 5,
        }
    }

    /// One line: no line breaks, no leading or trailing whitespace.
    fn assert_line(text: &str) {
        assert!(!text.contains(['\n', '\r']), "line break in {text:?}");
        assert_eq!(text.trim(), text, "untrimmed {text:?}");
    }

    /// The e2e fixtures, with links pointing at [`FEED_URL`]'s host.
    fn fixture(text: &str) -> Vec<u8> {
        text.replace("{base}", "https://fuzz.example").into_bytes()
    }

    fn feed_seeds() -> Vec<Vec<u8>> {
        vec![
            Self::fixture(include_str!("../../e2e/fixtures/rss.xml")),
            Self::fixture(include_str!("../../e2e/fixtures/atom.xml")),
            Self::fixture(include_str!("../../e2e/fixtures/feed.json")),
            Self::fixture(include_str!("../../e2e/fixtures/blog-feed.xml")),
        ]
    }

    fn opml_seeds() -> Vec<Vec<u8>> {
        vec![Self::fixture(include_str!("../../e2e/fixtures/subscriptions.opml"))]
    }

    fn html_seeds() -> Vec<Vec<u8>> {
        vec![
            Self::fixture(include_str!("../../e2e/fixtures/blog.html")),
            b"<p>Hello <b>bold <i>both</i></b> <a href=\"/x\">link</a>.</p><ul><li>one<ul><li>two\
          </li></ul></li></ul><blockquote><p>quote</p></blockquote><pre>code\n  indented</pre>\
          <img src=\"/i.png\" alt=\"pic\"><h2>Heading</h2><hr>"
                .to_vec(),
        ]
    }

    fn discovery_seeds() -> Vec<Vec<u8>> {
        vec![
            Self::fixture(include_str!("../../e2e/fixtures/blog.html")),
            b"geohot.github.io/blog".to_vec(),
            b"substack astralcodexten".to_vec(),
        ]
    }
}
