//! Finding a feed's address: from the text typed into the Add Feed sheet,
//! or from the `<link rel="alternate">` of a web page served instead of a feed.

use buffer_model::{INPUT_BYTES_MAX, SourceKind, URL_BYTES_MAX};
use scraper::Html;
use url::Url;

/// Finds feed addresses in what the user types or a site serves.
#[derive(Clone, Copy, Debug)]
pub struct Discovery;

/// Why text typed into the Add Feed sheet is not a feed address.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum InputError {
    /// Nothing was typed.
    #[error("Enter a feed or website address, or a Substack name.")]
    Empty,
    /// The input exceeds [`INPUT_BYTES_MAX`] or [`URL_BYTES_MAX`].
    #[error("That address is too long.")]
    TooLong,
    /// Not a URL or Substack name.
    #[error("“{0}” is not a web address or a Substack name.")]
    Unrecognised(String),
}

impl Discovery {
    /// Parses the address typed into the Add Feed sheet.
    ///
    /// Accepts a feed or website URL, with or without a scheme, and, as a
    /// shortcut, a Substack publication: `name`, `@name`, or
    /// `substack <name or custom domain>`.
    ///
    /// # Errors
    ///
    /// Fails if the input is empty, too long, or neither of the above.
    pub fn parse_input(input: &str) -> Result<SourceKind, InputError> {
        let input = input.trim();
        if input.is_empty() {
            return Err(InputError::Empty);
        }
        if input.len() > INPUT_BYTES_MAX {
            return Err(InputError::TooLong);
        }
        let lower = input.to_ascii_lowercase();
        let words: Vec<&str> = lower.split_whitespace().collect();
        if let ["substack", rest] = words.as_slice() {
            return Self::substack(rest);
        }
        if lower.contains("://") || lower.contains('.') {
            return Self::url_input(input);
        }
        Self::substack(&lower)
    }

    fn url_input(input: &str) -> Result<SourceKind, InputError> {
        if input.len() > URL_BYTES_MAX {
            return Err(InputError::TooLong);
        }
        let with_scheme =
            if input.contains("://") { input.to_owned() } else { format!("https://{input}") };
        let url =
            Url::parse(&with_scheme).map_err(|_| InputError::Unrecognised(input.to_owned()))?;
        let valid = matches!(url.scheme(), "http" | "https") && url.host_str().is_some();
        if !valid {
            return Err(InputError::Unrecognised(input.to_owned()));
        }
        // Normalising percent-encodes, so the URL can outgrow the text typed.
        if url.as_str().len() > URL_BYTES_MAX {
            return Err(InputError::TooLong);
        }
        Ok(SourceKind::from_feed_url(&url))
    }

    fn substack(name_or_url: &str) -> Result<SourceKind, InputError> {
        if name_or_url.contains('.') || name_or_url.contains("://") {
            let kind = Self::url_input(name_or_url)?;
            return Ok(match kind {
                // `substack example.com` means a Substack on a custom domain.
                SourceKind::Feed { url } => {
                    let url =
                        Url::parse(&url).map_err(|_| InputError::Unrecognised(url.clone()))?;
                    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
                    SourceKind::Substack { host }
                }
                other => other,
            });
        }
        let name = name_or_url.trim_start_matches('@');
        let valid = (1..=63).contains(&name.len())
            && name
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
            && !name.starts_with('-');
        if !valid {
            return Err(InputError::Unrecognised(name_or_url.to_owned()));
        }
        Ok(SourceKind::Substack { host: format!("{name}.substack.com") })
    }

    /// The first `<link rel="alternate">` feed a web page names, resolved against
    /// `base` and bounded, if it is http(s).
    #[must_use]
    pub fn feed_link(html: &str, base: Option<&Url>) -> Option<String> {
        const FEED_TYPES: [&str; 3] =
            ["application/rss+xml", "application/atom+xml", "application/feed+json"];
        let document = Html::parse_document(html);
        document.tree.nodes().find_map(|node| {
            let element = node.value().as_element()?;
            let is_alternate = element.name() == "link"
                && element.attr("rel").is_some_and(|rel| rel.eq_ignore_ascii_case("alternate"))
                && element.attr("type").is_some_and(|kind| FEED_TYPES.contains(&kind.trim()));
            if !is_alternate {
                return None;
            }
            let href = element.attr("href")?;
            let url = match base {
                Some(base) => base.join(href).ok()?,
                None => Url::parse(href).ok()?,
            };
            let allowed = matches!(url.scheme(), "http" | "https");
            let url: String = url.into();
            (allowed && url.len() <= URL_BYTES_MAX).then_some(url)
        })
    }
}
