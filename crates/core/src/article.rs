//! The reading model: an article as a flat list of styled blocks.
//!
//! Feeds deliver HTML, but the reader never renders HTML. Ingest converts it
//! once, off the UI thread, into this small model. That makes rendering cheap
//! and sanitisation structural: scripts, styles, and trackers simply have no
//! representation here.

use core::ops::Range;

use serde::{Deserialize, Serialize};

/// A converted article, ready to render.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Article {
    /// Blocks in reading order.
    pub blocks: Vec<Block>,
    /// True if the source was cut short by a limit.
    pub truncated: bool,
}

/// One vertical unit of an article.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Block {
    /// A heading, level 1 (largest) to 4.
    Heading {
        /// Heading level, clamped to `1..=4`.
        level: u8,
        /// Heading text.
        text: RichText,
    },
    /// A paragraph of body text.
    Paragraph(RichText),
    /// A paragraph inside a block quote.
    Quote {
        /// Quote nesting depth, at least 1.
        depth: u8,
        /// Quoted text.
        text: RichText,
    },
    /// One paragraph of a bulleted or numbered list item.
    ListItem {
        /// List nesting depth, at least 1.
        depth: u8,
        /// What to draw before the text.
        marker: ListMarker,
        /// Item text.
        text: RichText,
    },
    /// Preformatted text, shown monospaced with whitespace preserved.
    Code(String),
    /// An image, shown as a link because the reader is text-first.
    Image {
        /// Alternative text, possibly empty.
        alt: String,
        /// Absolute image URL.
        url: String,
    },
    /// A thematic break.
    Rule,
}

/// The marker in front of a list paragraph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListMarker {
    /// First paragraph of a bulleted item.
    Bullet,
    /// First paragraph of a numbered item.
    Number(u32),
    /// A later paragraph of the same item: indented, no marker.
    Continuation,
}

/// Text with styled ranges.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RichText {
    /// The plain text.
    pub text: String,
    /// Styled byte ranges of `text`, ordered by start; ranges may nest.
    pub spans: Vec<Span>,
}

/// A styled byte range of a [`RichText`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    /// Byte range into the text; both ends lie on character boundaries.
    pub range: Range<usize>,
    /// How the range is styled.
    pub style: SpanStyle,
}

/// The style of a [`Span`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpanStyle {
    /// Strong emphasis.
    Bold,
    /// Emphasis.
    Italic,
    /// Inline code.
    Code,
    /// A hyperlink to an absolute URL.
    Link(String),
}

impl Article {
    /// Total bytes of text across all blocks.
    #[must_use]
    pub fn text_len(&self) -> usize {
        self.blocks.iter().map(Block::text_len).sum()
    }

    /// The first paragraph-like text, for previews.
    #[must_use]
    pub fn first_text(&self) -> Option<&str> {
        self.blocks.iter().find_map(|block| match block {
            Block::Paragraph(text) | Block::Quote { text, .. } | Block::ListItem { text, .. } => {
                Some(text.text.as_str())
            }
            _ => None,
        })
    }

    /// Checks the structural invariants of the model.
    pub fn assert_valid(&self) {
        for block in &self.blocks {
            block.assert_valid();
        }
    }
}

impl Block {
    fn text_len(&self) -> usize {
        match self {
            Self::Heading { text, .. }
            | Self::Paragraph(text)
            | Self::Quote { text, .. }
            | Self::ListItem { text, .. } => text.text.len(),
            Self::Code(code) => code.len(),
            Self::Image { alt, .. } => alt.len(),
            Self::Rule => 0,
        }
    }

    fn assert_valid(&self) {
        match self {
            Self::Heading { level, text } => {
                assert!((1..=4).contains(level));
                text.assert_valid();
            }
            Self::Quote { depth, text } | Self::ListItem { depth, text, .. } => {
                assert!(*depth >= 1);
                text.assert_valid();
            }
            Self::Paragraph(text) => text.assert_valid(),
            Self::Code(_) | Self::Image { .. } | Self::Rule => {}
        }
    }
}

impl RichText {
    fn assert_valid(&self) {
        assert!(!self.text.is_empty(), "empty text blocks are dropped during conversion");
        let mut previous_start = 0;
        for span in &self.spans {
            assert!(span.range.start < span.range.end, "empty span {:?}", span.range);
            assert!(span.range.end <= self.text.len());
            assert!(self.text.is_char_boundary(span.range.start));
            assert!(self.text.is_char_boundary(span.range.end));
            assert!(span.range.start >= previous_start, "spans out of order");
            previous_start = span.range.start;
        }
    }
}
