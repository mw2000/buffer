//! Rendering [`RichText`] as GPUI text with clickable links.

use core::ops::Range;

use buffer_model::{RichText, SpanStyle};
use gpui::{
    AnyElement, ElementId, FontStyle, FontWeight, HighlightStyle, InteractiveText, IntoElement,
    SharedString, StyledText,
};

use crate::Theme;

/// A text element for `text`; links open in the browser when clicked.
/// Renders styled article text.
#[derive(Clone, Copy, Debug)]
pub struct RichTextView;

impl RichTextView {
    /// Styled, wrapping text whose links open in the browser.
    pub fn element(id: impl Into<ElementId>, text: &RichText, theme: &Theme) -> AnyElement {
        let content = SharedString::from(text.text.clone());
        let styled = StyledText::new(content).with_highlights(Self::highlights(text, theme));
        let (ranges, urls): (Vec<Range<usize>>, Vec<String>) = text
            .spans
            .iter()
            .filter_map(|span| match &span.style {
                SpanStyle::Link(url) => Some((span.range.clone(), url.clone())),
                _ => None,
            })
            .unzip();
        if ranges.is_empty() {
            return styled.into_any_element();
        }
        InteractiveText::new(id, styled)
            .on_click(ranges, move |index, _window, cx| {
                if let Some(url) = urls.get(index) {
                    cx.open_url(url);
                }
            })
            .into_any_element()
    }

    /// GPUI wants sorted, non-overlapping highlights, while spans nest (a link
    /// inside bold text). Cut the text at every span boundary and give each
    /// piece the combined style of the spans covering it.
    fn highlights(text: &RichText, theme: &Theme) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut cuts: Vec<usize> =
            text.spans.iter().flat_map(|span| [span.range.start, span.range.end]).collect();
        cuts.sort_unstable();
        cuts.dedup();

        let mut highlights = Vec::with_capacity(cuts.len());
        for pair in cuts.windows(2) {
            let &[start, end] = pair else { continue };
            let mut covering = text
                .spans
                .iter()
                .filter(|span| span.range.start <= start && end <= span.range.end)
                .peekable();
            if covering.peek().is_none() {
                continue;
            }
            let mut style = HighlightStyle::default();
            for span in covering {
                Self::apply(&mut style, &span.style, theme);
            }
            highlights.push((start..end, style));
        }
        highlights
    }

    fn apply(style: &mut HighlightStyle, span: &SpanStyle, theme: &Theme) {
        match span {
            SpanStyle::Bold => style.font_weight = Some(FontWeight::SEMIBOLD),
            SpanStyle::Italic => style.font_style = Some(FontStyle::Italic),
            SpanStyle::Code => style.background_color = Some(theme.code_bg),
            // NetNewsWire's links: coloured, not underlined.
            SpanStyle::Link(_) => style.color = Some(theme.link),
        }
    }
}
