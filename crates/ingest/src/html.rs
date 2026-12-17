//! HTML to [`Article`] conversion.
//!
//! The DOM is walked iteratively (open/close edges, no recursion), with an
//! explicit, bounded stack of what each open element contributed. Elements
//! nested deeper than [`HTML_DEPTH_MAX`] still contribute text, but no
//! structure, so hostile nesting costs nothing but bytes.

use buffer_model::{
    ARTICLE_BLOCKS_MAX, ARTICLE_TEXT_BYTES_MAX, Article, BLOCK_SPANS_MAX, Block, Bounded,
    HTML_DEPTH_MAX, INDENT_DEPTH_MAX, ListMarker, RichText, Span, SpanStyle, URL_BYTES_MAX,
};
use scraper::Html;
use scraper::node::{Element, Node};
use url::Url;

/// What an open element contributed, undone when it closes.
#[derive(Clone, Copy, Debug)]
pub enum Frame {
    /// Contributed nothing structural.
    Plain,
    /// Started a block; flush when it closes.
    Block,
    /// Set the heading level.
    Heading,
    /// Pushed a list.
    List,
    /// Started a list item.
    ListItem,
    /// Increased quote depth.
    Quote,
    /// Entered preformatted text.
    Pre,
    /// Opened a styled span; the index is into `open_spans`.
    Inline,
}

/// A styled span still open: its style and where its text starts.
#[derive(Debug)]
pub struct OpenSpan {
    style: SpanStyle,
    start: usize,
}

/// One open list: whether it is numbered, and its next number.
#[derive(Debug)]
pub struct ListState {
    ordered: bool,
    next_number: u32,
}

/// Converts HTML into an [`Article`] in one iterative walk of the DOM.
#[derive(Debug)]
pub struct HtmlConverter<'a> {
    base: Option<&'a Url>,
    blocks: Vec<Block>,
    text_bytes: usize,
    truncated: bool,
    /// Set when a limit is reached; the walk stops.
    full: bool,

    text: String,
    spans: Vec<Span>,
    open_spans: Vec<OpenSpan>,
    pending_space: bool,

    stack: Vec<Frame>,
    /// Open elements beyond `HTML_DEPTH_MAX`, which have no frame.
    overflow_depth: usize,
    /// Open elements inside a skipped subtree (scripts, styles, ...).
    skip_depth: usize,

    heading_level: Option<u8>,
    lists: Vec<ListState>,
    /// Marker for the next block flushed inside a list item, if in one.
    marker: Option<ListMarker>,
    quote_depth: u8,
    pre_depth: u8,
}

impl<'a> HtmlConverter<'a> {
    /// Converts an HTML fragment into an article. Relative links resolve against
    /// `base`. Never fails: unknown markup degrades to text.
    #[must_use]
    pub fn to_article(html: &str, base: Option<&'a Url>) -> Article {
        let document = Html::parse_fragment(html);
        let mut converter = Self::new(base);
        for edge in document.tree.root().traverse() {
            if converter.full {
                break;
            }
            match edge {
                ego_tree::iter::Edge::Open(node) => converter.open(node.value()),
                ego_tree::iter::Edge::Close(node) => converter.close(node.value()),
            }
        }
        let article = converter.finish();
        article.assert_valid();
        article
    }

    /// Converts an HTML fragment into a single line of plain text.
    #[must_use]
    pub fn to_plain_line(html: &str, max_bytes: usize) -> String {
        if !html.contains('<') && !html.contains('&') {
            return Bounded::clean_line(html, max_bytes);
        }
        let fragment = Html::parse_fragment(html);
        let text: String = fragment.root_element().text().collect();
        Bounded::clean_line(&text, max_bytes)
    }

    fn is_skipped(name: &str) -> bool {
        matches!(
            name,
            "script"
                | "style"
                | "noscript"
                | "iframe"
                | "svg"
                | "math"
                | "template"
                | "head"
                | "title"
                | "form"
                | "button"
                | "select"
                | "textarea"
                | "video"
                | "audio"
                | "object"
                | "embed"
                | "canvas"
        )
    }

    fn is_block(name: &str) -> bool {
        matches!(
            name,
            "p" | "div"
                | "section"
                | "article"
                | "header"
                | "footer"
                | "main"
                | "aside"
                | "nav"
                | "figure"
                | "figcaption"
                | "table"
                | "thead"
                | "tbody"
                | "tr"
                | "dl"
                | "dt"
                | "dd"
                | "details"
                | "summary"
                | "center"
                | "address"
                | "body"
                | "html"
        )
    }

    fn new(base: Option<&'a Url>) -> Self {
        Self {
            base,
            blocks: Vec::new(),
            text_bytes: 0,
            truncated: false,
            full: false,
            text: String::new(),
            spans: Vec::new(),
            open_spans: Vec::new(),
            pending_space: false,
            stack: Vec::with_capacity(HTML_DEPTH_MAX),
            overflow_depth: 0,
            skip_depth: 0,
            heading_level: None,
            lists: Vec::new(),
            marker: None,
            quote_depth: 0,
            pre_depth: 0,
        }
    }

    fn open(&mut self, node: &Node) {
        match node {
            Node::Element(element) => self.open_element(element),
            Node::Text(text) if self.skip_depth == 0 => self.push_text(text),
            _ => {}
        }
    }

    fn close(&mut self, node: &Node) {
        if let Node::Element(_) = node {
            self.close_element();
        }
    }

    fn open_element(&mut self, element: &Element) {
        if self.skip_depth > 0 || Self::is_skipped(element.name()) {
            self.skip_depth += 1;
            return;
        }
        if self.stack.len() >= HTML_DEPTH_MAX {
            self.overflow_depth += 1;
            return;
        }
        let frame = self.enter(element);
        self.stack.push(frame);
        assert!(self.stack.len() <= HTML_DEPTH_MAX);
    }

    fn close_element(&mut self) {
        if self.skip_depth > 0 {
            self.skip_depth -= 1;
            return;
        }
        if self.overflow_depth > 0 {
            self.overflow_depth -= 1;
            return;
        }
        let Some(frame) = self.stack.pop() else {
            return; // The fragment root closes after its children.
        };
        self.leave(frame);
    }

    /// Applies an element's effect and returns the frame that undoes it.
    fn enter(&mut self, element: &Element) -> Frame {
        let name = element.name();
        match name {
            "br" => {
                self.push_raw("\n");
                Frame::Plain
            }
            "hr" => {
                self.flush();
                self.push_block(Block::Rule);
                Frame::Plain
            }
            "img" => {
                self.push_image(element);
                Frame::Plain
            }
            "td" | "th" => {
                self.pending_space = !self.text.is_empty();
                Frame::Plain
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flush();
                let level = name.as_bytes()[1].saturating_sub(b'0').min(4);
                self.heading_level = Some(level);
                Frame::Heading
            }
            "ul" | "ol" => {
                self.flush();
                let start = element.attr("start").and_then(|value| value.trim().parse().ok());
                self.lists
                    .push(ListState { ordered: name == "ol", next_number: start.unwrap_or(1) });
                Frame::List
            }
            "li" => {
                self.flush();
                self.marker = Some(self.next_list_marker());
                Frame::ListItem
            }
            "blockquote" => {
                self.flush();
                self.quote_depth = self.quote_depth.saturating_add(1);
                Frame::Quote
            }
            "pre" => {
                self.flush();
                self.pre_depth = self.pre_depth.saturating_add(1);
                Frame::Pre
            }
            _ if Self::is_block(name) => {
                self.flush();
                Frame::Block
            }
            _ => match self.inline_style(element) {
                Some(style) => {
                    self.open_span(style);
                    Frame::Inline
                }
                None => Frame::Plain,
            },
        }
    }

    fn leave(&mut self, frame: Frame) {
        match frame {
            Frame::Plain => {}
            Frame::Block => self.flush(),
            Frame::Heading => {
                self.flush();
                self.heading_level = None;
            }
            Frame::List => {
                self.flush();
                self.lists.pop();
            }
            Frame::ListItem => {
                self.flush();
                self.marker = None;
            }
            Frame::Quote => {
                self.flush();
                self.quote_depth = self.quote_depth.saturating_sub(1);
            }
            Frame::Pre => {
                self.flush();
                self.pre_depth = self.pre_depth.saturating_sub(1);
            }
            Frame::Inline => self.close_span(),
        }
    }

    fn inline_style(&self, element: &Element) -> Option<SpanStyle> {
        match element.name() {
            "b" | "strong" => Some(SpanStyle::Bold),
            "i" | "em" | "cite" => Some(SpanStyle::Italic),
            "code" | "kbd" | "samp" | "tt" if self.pre_depth == 0 => Some(SpanStyle::Code),
            "a" => element.attr("href").and_then(|href| self.resolve(href)).map(SpanStyle::Link),
            _ => None,
        }
    }

    fn next_list_marker(&mut self) -> ListMarker {
        let Some(list) = self.lists.last_mut().filter(|list| list.ordered) else {
            return ListMarker::Bullet;
        };
        let number = list.next_number;
        list.next_number = list.next_number.saturating_add(1);
        ListMarker::Number(number)
    }

    fn resolve(&self, href: &str) -> Option<String> {
        let href = href.trim();
        let url = match self.base {
            Some(base) => base.join(href).ok()?,
            None => Url::parse(href).ok()?,
        };
        let allowed = matches!(url.scheme(), "http" | "https" | "mailto");
        let url: String = url.into();
        (allowed && url.len() <= URL_BYTES_MAX).then_some(url)
    }

    fn push_image(&mut self, element: &Element) {
        let Some(url) = element.attr("src").and_then(|src| self.resolve(src)) else {
            return;
        };
        let alt = Bounded::clean_line(element.attr("alt").unwrap_or_default(), 200);
        self.flush();
        self.push_block(Block::Image { alt, url });
    }

    fn open_span(&mut self, style: SpanStyle) {
        if self.pending_space && !self.text.is_empty() {
            self.push_raw(" ");
        }
        self.pending_space = false;
        self.open_spans.push(OpenSpan { style, start: self.text.len() });
    }

    fn close_span(&mut self) {
        let Some(open) = self.open_spans.pop() else { return };
        self.end_span(open.style, open.start);
    }

    fn end_span(&mut self, style: SpanStyle, start: usize) {
        let end = self.text.len();
        if start < end && self.spans.len() < BLOCK_SPANS_MAX {
            self.spans.push(Span { range: start..end, style });
        }
    }

    fn push_text(&mut self, text: &str) {
        if self.pre_depth > 0 {
            self.push_raw(text);
            return;
        }
        for word in text.split_inclusive(char::is_whitespace) {
            let trimmed = word.trim_end();
            if !trimmed.is_empty() {
                if self.pending_space && !self.text.is_empty() && !self.text.ends_with('\n') {
                    self.push_raw(" ");
                }
                self.pending_space = false;
                self.push_raw(trimmed);
            }
            if trimmed.len() < word.len() {
                self.pending_space = true;
            }
            if self.full {
                return;
            }
        }
    }

    fn push_raw(&mut self, text: &str) {
        if self.text_bytes + self.text.len() + text.len() > ARTICLE_TEXT_BYTES_MAX {
            self.truncated = true;
            self.full = true;
            return;
        }
        self.text.push_str(text);
    }

    /// Ends the current block, emitting it if it has any text.
    fn flush(&mut self) {
        // Spans still open end with this block and continue into the next.
        let end = self.text.len();
        for open in &mut self.open_spans {
            if open.start < end && self.spans.len() < BLOCK_SPANS_MAX {
                self.spans.push(Span { range: open.start..end, style: open.style.clone() });
            }
            open.start = 0;
        }
        let raw = core::mem::take(&mut self.text);
        self.pending_space = false;
        let mut spans = core::mem::take(&mut self.spans);

        if self.pre_depth > 0 {
            let code = raw.trim_matches('\n');
            if !code.trim().is_empty() {
                self.push_block(Block::Code(code.to_owned()));
            }
            return;
        }
        let trimmed_end = raw.trim_end().len();
        if trimmed_end == 0 {
            return;
        }
        let mut text = raw;
        text.truncate(trimmed_end);
        spans.retain_mut(|span| {
            span.range.end = span.range.end.min(trimmed_end);
            span.range.start < span.range.end
        });
        spans.sort_by_key(|span| span.range.start);
        let block = self.block_for(RichText { text, spans });
        self.push_block(block);
    }

    fn block_for(&mut self, text: RichText) -> Block {
        if let Some(level) = self.heading_level {
            return Block::Heading { level: level.max(1), text };
        }
        if let Some(marker) = self.marker {
            self.marker = Some(ListMarker::Continuation);
            let depth =
                u8::try_from(self.lists.len()).unwrap_or(u8::MAX).clamp(1, INDENT_DEPTH_MAX);
            return Block::ListItem { depth, marker, text };
        }
        if self.quote_depth > 0 {
            return Block::Quote { depth: self.quote_depth.min(INDENT_DEPTH_MAX), text };
        }
        Block::Paragraph(text)
    }

    fn push_block(&mut self, block: Block) {
        if self.blocks.len() >= ARTICLE_BLOCKS_MAX {
            self.truncated = true;
            self.full = true;
            return;
        }
        self.text_bytes += block.text_len();
        self.blocks.push(block);
    }

    fn finish(mut self) -> Article {
        self.open_spans.clear();
        if !self.full {
            self.flush();
        }
        Article { blocks: self.blocks, truncated: self.truncated }
    }
}
