//! What a source *is*: its kind, feed URL, title, and refresh interval.

use core::fmt;
use core::time::Duration;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::limits::{REFRESH_INTERVAL, REFRESH_INTERVAL_HN};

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
