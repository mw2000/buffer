//! Bounded string helpers.

/// Cuts text to a byte bound, on character boundaries.
#[derive(Clone, Copy, Debug)]
pub struct Bounded;

impl Bounded {
    /// Truncates `text` to at most `max_bytes`, cutting on a character boundary.
    #[must_use]
    pub fn truncated(text: &str, max_bytes: usize) -> &str {
        if text.len() <= max_bytes {
            return text;
        }
        let mut end = max_bytes;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        &text[..end]
    }

    /// Collapses runs of whitespace into single spaces, trims both ends, and
    /// truncates the result to `max_bytes`.
    #[must_use]
    pub fn clean_line(text: &str, max_bytes: usize) -> String {
        let mut out = String::with_capacity(text.len().min(max_bytes));
        for word in text.split_whitespace() {
            if out.len() + word.len() + 1 > max_bytes {
                if out.is_empty() {
                    out.push_str(Self::truncated(word, max_bytes));
                }
                break;
            }
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(word);
        }
        assert!(out.len() <= max_bytes);
        out
    }
}
