//! What a source *is*, as opposed to where its bytes come from.
//!
//! Hacker News, Substack, and the owner's favourite blogs are first-class
//! kinds: each knows its feed URL, its display name, how it is grouped in the
//! sidebar, and how often it changes. Everything else is a plain [`SourceKind::Feed`].

use core::fmt;
use core::time::Duration;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::limits::{INPUT_BYTES_MAX, REFRESH_INTERVAL, REFRESH_INTERVAL_HN, URL_BYTES_MAX};

/// Which Hacker News listing to follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HnList {
    /// The front page.
    FrontPage,
    /// The best stories of the last few days.
    Best,
}

/// A kind of source, with everything needed to fetch it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SourceKind {
    /// George Hotz's blog, geohot.github.io/blog.
    Geohot,
    /// Sam Altman's blog, blog.samaltman.com.
    SamAltman,
    /// Hacker News submissions, via hnrss.org.
    HackerNews(HnList),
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

/// Sidebar sections, in display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SourceGroup {
    /// Hacker News listings.
    HackerNews,
    /// Personal blogs, built in or added by URL.
    Blogs,
    /// Substack publications.
    Substack,
}

impl SourceGroup {
    /// All groups, in display order.
    pub const ALL: [Self; 3] = [Self::HackerNews, Self::Blogs, Self::Substack];

    /// Section heading.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::HackerNews => "Hacker News",
            Self::Blogs => "Blogs",
            Self::Substack => "Substack",
        }
    }
}

impl SourceKind {
    /// The sources a fresh install starts with.
    #[must_use]
    pub fn builtins() -> [Self; 3] {
        [Self::Geohot, Self::SamAltman, Self::HackerNews(HnList::FrontPage)]
    }

    /// The URL of the feed document to fetch.
    #[must_use]
    pub fn feed_url(&self) -> String {
        match self {
            Self::Geohot => "https://geohot.github.io/blog/feed.xml".to_owned(),
            Self::SamAltman => "https://blog.samaltman.com/posts.atom".to_owned(),
            Self::HackerNews(HnList::FrontPage) => {
                "https://hnrss.org/frontpage?count=50".to_owned()
            }
            Self::HackerNews(HnList::Best) => "https://hnrss.org/best?count=50".to_owned(),
            Self::Substack { host } => format!("https://{host}/feed"),
            Self::Feed { url } => url.clone(),
        }
    }

    /// The name shown before the first successful fetch.
    #[must_use]
    pub fn default_title(&self) -> String {
        if let Some(title) = self.fixed_title() {
            return title.to_owned();
        }
        match self {
            Self::Substack { host } => {
                host.strip_suffix(".substack.com").unwrap_or(host).to_owned()
            }
            Self::Feed { url } => Url::parse(url)
                .ok()
                .and_then(|url| url.host_str().map(str::to_owned))
                .unwrap_or_else(|| url.clone()),
            Self::Geohot | Self::SamAltman | Self::HackerNews(_) => String::new(),
        }
    }

    /// Built-in sources keep a curated name instead of their feed's title.
    #[must_use]
    pub fn fixed_title(&self) -> Option<&'static str> {
        match self {
            Self::Geohot => Some("geohot"),
            Self::SamAltman => Some("Sam Altman"),
            Self::HackerNews(HnList::FrontPage) => Some("Front Page"),
            Self::HackerNews(HnList::Best) => Some("Best"),
            Self::Substack { .. } | Self::Feed { .. } => None,
        }
    }

    /// The sidebar section this source belongs to.
    #[must_use]
    pub fn group(&self) -> SourceGroup {
        match self {
            Self::HackerNews(_) => SourceGroup::HackerNews,
            Self::Substack { .. } => SourceGroup::Substack,
            Self::Geohot | Self::SamAltman | Self::Feed { .. } => SourceGroup::Blogs,
        }
    }

    /// How often to refresh this source when it is healthy.
    #[must_use]
    pub fn refresh_interval(&self) -> Duration {
        match self {
            Self::HackerNews(_) => REFRESH_INTERVAL_HN,
            _ => REFRESH_INTERVAL,
        }
    }

    /// Classifies a feed URL, recognising the first-class kinds.
    #[must_use]
    pub fn from_feed_url(url: &Url) -> Self {
        let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
        let host = host.strip_prefix("www.").unwrap_or(&host);
        let path = url.path().trim_end_matches('/');
        match (host, path) {
            ("geohot.github.io", _) => Self::Geohot,
            ("blog.samaltman.com", _) => Self::SamAltman,
            ("hnrss.org", "/frontpage") | ("news.ycombinator.com", "" | "/news") => {
                Self::HackerNews(HnList::FrontPage)
            }
            ("hnrss.org" | "news.ycombinator.com", "/best") => Self::HackerNews(HnList::Best),
            (host, _) if host.ends_with(".substack.com") => {
                Self::Substack { host: host.to_owned() }
            }
            _ => {
                let mut url = url.clone();
                url.set_fragment(None);
                Self::Feed { url: url.into() }
            }
        }
    }
}

impl fmt::Display for SourceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.default_title())
    }
}

/// What the user asked for in the add-source bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceInput {
    /// Subscribe to one source.
    Source(SourceKind),
    /// Import every feed listed in an OPML file at this path.
    Opml {
        /// File system path, possibly starting with `~`.
        path: String,
    },
}

/// Why add-source input was not understood.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum InputError {
    /// Nothing was typed.
    #[error("type a Substack name, a feed URL, `hn`, or a path to an .opml file")]
    Empty,
    /// The input exceeds [`INPUT_BYTES_MAX`] or [`URL_BYTES_MAX`].
    #[error("that is too long to be a feed")]
    TooLong,
    /// Not a URL, alias, Substack name, or OPML path.
    #[error("not a feed URL, Substack name, or .opml path: {0}")]
    Unrecognised(String),
}

/// Parses what the user typed into the add-source bar.
///
/// Accepts, in order of precedence: aliases (`hn`, `hn best`, `geohot`,
/// `sama`), `substack <name-or-url>`, OPML paths, URLs (with or without a
/// scheme), and bare Substack publication names.
///
/// # Errors
///
/// Fails if the input is empty, too long, or none of the above.
pub fn parse_input(input: &str) -> Result<SourceInput, InputError> {
    let input = input.trim();
    if input.is_empty() {
        return Err(InputError::Empty);
    }
    if input.len() > INPUT_BYTES_MAX {
        return Err(InputError::TooLong);
    }
    let lower = input.to_ascii_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();

    if let Some(kind) = alias(&words) {
        return Ok(SourceInput::Source(kind));
    }
    if let ["substack", rest] = words.as_slice() {
        return substack(rest).map(SourceInput::Source);
    }
    if is_opml_path(input) {
        let path = input.strip_prefix("file://").unwrap_or(input);
        return Ok(SourceInput::Opml { path: path.to_owned() });
    }
    if lower.contains("://") || lower.contains('.') {
        return url_input(input).map(SourceInput::Source);
    }
    substack(&lower).map(SourceInput::Source)
}

fn alias(words: &[&str]) -> Option<SourceKind> {
    let kind = match words {
        ["geohot" | "geohot's"] | ["george", "hotz"] => SourceKind::Geohot,
        ["sama" | "altman"] | ["sam", "altman"] => SourceKind::SamAltman,
        ["hn" | "hackernews"] | ["hacker", "news"] | ["hn", "front" | "frontpage" | "top"] => {
            SourceKind::HackerNews(HnList::FrontPage)
        }
        ["hn", "best"] | ["hacker", "news", "best"] => SourceKind::HackerNews(HnList::Best),
        _ => return None,
    };
    Some(kind)
}

fn is_opml_path(input: &str) -> bool {
    let is_opml = std::path::Path::new(input)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("opml"));
    is_opml
        || input.get(..7).is_some_and(|scheme| scheme.eq_ignore_ascii_case("file://"))
        || input.starts_with('/')
        || input.starts_with("~/")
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
