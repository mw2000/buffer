//! What a source *is*, and how the Add Feed sheet's text becomes one.

use core::fmt;
use core::time::Duration;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::limits::{INPUT_BYTES_MAX, REFRESH_INTERVAL, REFRESH_INTERVAL_HN, URL_BYTES_MAX};

/// A kind of source, with everything needed to fetch it.
///
/// Every source is a feed the user added. Two kinds get small conveniences
/// that work for anyone: Substack publications (added by name) and Hacker
/// News feeds (points, comment counts, and a link to the discussion).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SourceKind {
    /// A Hacker News feed from hnrss.org or news.ycombinator.com.
    HackerNews {
        /// Absolute URL of the feed document.
        url: String,
    },
    /// A Substack publication, by host: `name.substack.com` or a custom domain.
    Substack {
        /// Lowercase host name serving the publication.
        host: String,
    },
    /// Any other RSS, Atom, or JSON feed.
    Feed {
        /// Absolute http(s) URL of the feed document.
        url: String,
    },
}

impl SourceKind {
    /// The URL of the feed document to fetch.
    #[must_use]
    pub fn feed_url(&self) -> String {
        match self {
            Self::Substack { host } => format!("https://{host}/feed"),
            Self::HackerNews { url } | Self::Feed { url } => url.clone(),
        }
    }

    /// The name shown before the first successful fetch.
    #[must_use]
    pub fn default_title(&self) -> String {
        match self {
            Self::Substack { host } => {
                host.strip_suffix(".substack.com").unwrap_or(host).to_owned()
            }
            Self::HackerNews { .. } => "Hacker News".to_owned(),
            Self::Feed { url } => Url::parse(url)
                .ok()
                .and_then(|url| {
                    url.host_str().map(|host| host.trim_start_matches("www.").to_owned())
                })
                .unwrap_or_else(|| url.clone()),
        }
    }

    /// How often to refresh this source when it is healthy.
    #[must_use]
    pub fn refresh_interval(&self) -> Duration {
        match self {
            Self::HackerNews { .. } => REFRESH_INTERVAL_HN,
            Self::Substack { .. } | Self::Feed { .. } => REFRESH_INTERVAL,
        }
    }

    /// Classifies a feed URL, recognising Hacker News and Substack.
    #[must_use]
    pub fn from_feed_url(url: &Url) -> Self {
        let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
        let host = host.strip_prefix("www.").unwrap_or(&host);
        let mut url = url.clone();
        url.set_fragment(None);
        match host {
            "hnrss.org" | "news.ycombinator.com" => Self::HackerNews { url: url.into() },
            host if host.ends_with(".substack.com") => Self::Substack { host: host.to_owned() },
            _ => Self::Feed { url: url.into() },
        }
    }
}

impl fmt::Display for SourceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.default_title())
    }
}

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
        return substack(rest);
    }
    if lower.contains("://") || lower.contains('.') {
        return url_input(input);
    }
    substack(&lower)
}

fn url_input(input: &str) -> Result<SourceKind, InputError> {
    if input.len() > URL_BYTES_MAX {
        return Err(InputError::TooLong);
    }
    let with_scheme =
        if input.contains("://") { input.to_owned() } else { format!("https://{input}") };
    let url = Url::parse(&with_scheme).map_err(|_| InputError::Unrecognised(input.to_owned()))?;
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
        let kind = url_input(name_or_url)?;
        return Ok(match kind {
            // `substack example.com` means a Substack on a custom domain.
            SourceKind::Feed { url } => {
                let url = Url::parse(&url).map_err(|_| InputError::Unrecognised(url.clone()))?;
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
