//! OPML import, so a whole Substack (or any reader's) subscription list can be
//! brought over in one step.

use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};
use url::Url;

use crate::limits::{OPML_BYTES_MAX, SOURCES_MAX, URL_BYTES_MAX};
use crate::source::SourceKind;

/// The feeds listed in an OPML document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OpmlImport {
    /// Distinct sources, in document order, at most [`SOURCES_MAX`].
    pub sources: Vec<SourceKind>,
    /// Outlines that had a feed URL we could not use, or exceeded the limit.
    pub skipped: usize,
}

/// Why an OPML document could not be read at all.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OpmlError {
    /// The document exceeds [`OPML_BYTES_MAX`].
    #[error("OPML file is too large ({0} bytes)")]
    TooLarge(usize),
    /// The document is not well-formed XML.
    #[error("OPML file is not valid XML: {0}")]
    Malformed(String),
    /// The document lists no feeds.
    #[error("OPML file lists no feeds")]
    Empty,
}

/// Extracts every `xmlUrl` from the document's outlines.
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
    loop {
        let event = reader
            .read_event_into(&mut buffer)
            .map_err(|error| OpmlError::Malformed(error.to_string()))?;
        match event {
            Event::Start(element) | Event::Empty(element)
                if element.local_name().as_ref().eq_ignore_ascii_case("outline") =>
            {
                let feed_url = element.attributes().flatten().find_map(|attribute| {
                    let is_feed =
                        attribute.key.local_name().as_ref().eq_ignore_ascii_case("xmlUrl");
                    is_feed.then(|| {
                        attribute
                            .normalized_value(XmlVersion::Implicit1_0)
                            .map(std::borrow::Cow::into_owned)
                    })
                });
                if let Some(feed_url) = feed_url {
                    add(&mut import, feed_url.ok().as_deref());
                }
            }
            Event::Eof => break,
            _ => {}
        }
        buffer.clear();
    }
    if import.sources.is_empty() {
        return Err(OpmlError::Empty);
    }
    assert!(import.sources.len() <= SOURCES_MAX);
    Ok(import)
}

fn add(import: &mut OpmlImport, feed_url: Option<&str>) {
    let kind = feed_url
        .map(str::trim)
        .filter(|url| url.len() <= URL_BYTES_MAX)
        .and_then(|url| Url::parse(url).ok())
        .filter(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
        .map(|url| SourceKind::from_feed_url(&url));
    match kind {
        Some(kind) if import.sources.contains(&kind) => {}
        Some(kind) if import.sources.len() < SOURCES_MAX => import.sources.push(kind),
        _ => import.skipped += 1,
    }
}
