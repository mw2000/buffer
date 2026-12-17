//! OPML import and export of subscriptions, the way readers trade them.
//!
//! Folders are outlines without a feed URL. Buffer's folders do not nest,
//! so, as in `NetNewsWire`, a feed nested several folders deep is imported
//! into its outermost folder.

use core::fmt::Write as _;

use buffer_library::{FolderId, Library};
use buffer_model::{OPML_BYTES_MAX, OPML_DEPTH_MAX, SOURCES_MAX, SourceKind, URL_BYTES_MAX};
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use url::Url;

/// Reads and writes OPML subscription lists.
#[derive(Clone, Copy, Debug)]
pub struct Opml;

/// One feed listed in an OPML document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpmlFeed {
    /// What to subscribe to.
    pub kind: SourceKind,
    /// The name of its outermost enclosing folder outline, if any.
    pub folder: Option<String>,
}

/// The feeds listed in an OPML document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpmlImport {
    /// Distinct feeds, in document order, at most [`SOURCES_MAX`].
    pub feeds: Vec<OpmlFeed>,
    /// Outlines that had a feed URL we could not use, or exceeded the limit.
    pub skipped: usize,
}

/// Why an OPML document could not be read at all.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OpmlError {
    /// The document exceeds [`OPML_BYTES_MAX`].
    #[error("The file is too large to be an OPML subscription list.")]
    TooLarge(usize),
    /// The document is not well-formed XML.
    #[error("The file is not a valid OPML document: {0}")]
    Malformed(String),
    /// The document lists no feeds.
    #[error("The file lists no feeds.")]
    Empty,
}

impl Opml {
    /// Reads every feed outline, with the folder it is in.
    ///
    /// # Errors
    ///
    /// Fails if the document is too large, malformed, or lists no feeds.
    pub fn parse(document: &[u8]) -> Result<OpmlImport, OpmlError> {
        if document.len() > OPML_BYTES_MAX {
            return Err(OpmlError::TooLarge(document.len()));
        }
        let mut reader = Reader::from_reader(document);
        let mut buffer = Vec::new();
        let mut import = OpmlImport::default();
        // Open outlines: the folder name of each, or `None` for one that is
        // not a folder. Only the first OPML_DEPTH_MAX are kept; `depth` counts all.
        let mut open: Vec<Option<String>> = Vec::with_capacity(OPML_DEPTH_MAX);
        let mut depth: usize = 0;
        loop {
            let event = reader
                .read_event_into(&mut buffer)
                .map_err(|error| OpmlError::Malformed(error.to_string()))?;
            match event {
                Event::Start(element) if Self::is_outline(&element) => {
                    let feed_url = Self::attribute(&element, "xmlUrl");
                    if let Some(url) = &feed_url {
                        Self::add(&mut import, url, Self::outermost(&open));
                    }
                    if open.len() < OPML_DEPTH_MAX {
                        let name = Self::attribute(&element, "title")
                            .or_else(|| Self::attribute(&element, "text"));
                        let name = name
                            .map(|name| Library::clean_name(&name))
                            .filter(|name| !name.is_empty());
                        open.push(if feed_url.is_none() { name } else { None });
                    }
                    depth += 1;
                }
                Event::Empty(element) if Self::is_outline(&element) => {
                    if let Some(url) = Self::attribute(&element, "xmlUrl") {
                        Self::add(&mut import, &url, Self::outermost(&open));
                    }
                }
                Event::End(element)
                    if element.local_name().as_ref().eq_ignore_ascii_case("outline") =>
                {
                    depth = depth.saturating_sub(1);
                    open.truncate(depth.min(OPML_DEPTH_MAX));
                }
                Event::Eof => break,
                _ => {}
            }
            buffer.clear();
        }
        if import.feeds.is_empty() {
            return Err(OpmlError::Empty);
        }
        assert!(import.feeds.len() <= SOURCES_MAX);
        Ok(import)
    }

    fn is_outline(element: &BytesStart<'_>) -> bool {
        element.local_name().as_ref().eq_ignore_ascii_case("outline")
    }

    fn attribute(element: &BytesStart<'_>, name: &str) -> Option<String> {
        element.attributes().flatten().find_map(|attribute| {
            let matches = attribute.key.local_name().as_ref().eq_ignore_ascii_case(name);
            matches
                .then(|| attribute.normalized_value(XmlVersion::Implicit1_0).ok())
                .flatten()
                .map(std::borrow::Cow::into_owned)
        })
    }

    fn outermost(open: &[Option<String>]) -> Option<String> {
        open.iter().flatten().next().cloned()
    }

    fn add(import: &mut OpmlImport, feed_url: &str, folder: Option<String>) {
        let kind = Some(feed_url.trim())
            .filter(|url| url.len() <= URL_BYTES_MAX)
            .and_then(|url| Url::parse(url).ok())
            .filter(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
            .map(|url| SourceKind::from_feed_url(&url));
        match kind {
            Some(kind) if import.feeds.iter().any(|feed| feed.kind == kind) => {}
            Some(kind) if import.feeds.len() < SOURCES_MAX => {
                import.feeds.push(OpmlFeed { kind, folder });
            }
            _ => import.skipped += 1,
        }
    }

    /// Writes the library's subscriptions as OPML 2.0: top-level feeds, then
    /// one outline per folder, each sorted by name.
    #[must_use]
    pub fn export(library: &Library) -> String {
        let mut out = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<opml version=\"2.0\">\n  <head>\n    \
         <title>Buffer Subscriptions</title>\n  </head>\n  <body>\n",
        );
        Self::write_feeds(&mut out, library, None, "    ");
        let mut folders: Vec<_> = library.folders().collect();
        folders.sort_by_cached_key(|folder| (folder.name.to_lowercase(), folder.id));
        for folder in folders {
            let name = Self::escape(&folder.name);
            let _ = writeln!(out, "    <outline text=\"{name}\" title=\"{name}\">");
            Self::write_feeds(&mut out, library, Some(folder.id), "      ");
            out.push_str("    </outline>\n");
        }
        out.push_str("  </body>\n</opml>\n");
        out
    }

    fn write_feeds(out: &mut String, library: &Library, folder: Option<FolderId>, indent: &str) {
        let mut sources: Vec<_> = library.sources_in(folder).collect();
        sources.sort_by_cached_key(|source| (source.name().to_lowercase(), source.id));
        for source in sources {
            let name = Self::escape(source.name());
            let url = Self::escape(&source.kind.feed_url());
            let _ = write!(
                out,
                "{indent}<outline text=\"{name}\" title=\"{name}\" type=\"rss\" xmlUrl=\"{url}\""
            );
            if let Some(site) = &source.site_url {
                let _ = write!(out, " htmlUrl=\"{}\"", Self::escape(site));
            }
            out.push_str("/>\n");
        }
    }

    fn escape(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&apos;"),
                c if c.is_control() => {}
                c => out.push(c),
            }
        }
        out
    }
}
