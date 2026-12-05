//! A deterministic synthetic web.
//!
//! Every URL maps to a site whose behaviour is a pure function of the run's
//! seed, the URL, and the simulated time: posts appear on a schedule, some get
//! edited, Hacker News scores climb. Sites come in every format Buffer reads
//! and many it must reject, with markup chosen to hit the HTML converter's
//! limits (deep nesting, huge articles, scripts, broken tags).

use core::fmt::Write as _;
use core::time::Duration;

use buffer_core::engine::FetchError;
use buffer_core::hash::fnv1a;
use buffer_core::limits::{FEED_BYTES_MAX, HTML_DEPTH_MAX};
use buffer_core::prng::Prng;
use buffer_core::time::Timestamp;

/// Simulated time starts here (2026-01-01), so feeds have plausible dates.
pub const SIM_EPOCH: Timestamp = Timestamp(1_767_225_600_000);

const HOUR: u64 = 60 * 60 * 1000;
const DAY: u64 = 24 * HOUR;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Rss,
    Atom,
    Json,
    /// Not XML or JSON at all.
    Broken,
    /// HTTP 404.
    Missing,
}

/// A site's fixed personality, derived from the seed and its URL.
#[allow(clippy::struct_excessive_bools, reason = "independent traits of a synthetic site")]
struct Profile {
    format: Format,
    period: u64,
    listed: u64,
    edits: bool,
    guids: bool,
    dates: bool,
    future_dates: bool,
    duplicate_guids: bool,
    rng_seed: u64,
}

/// A successful response.
#[derive(Debug)]
pub struct Page {
    /// The URL that served the body, after redirects.
    pub served_from: String,
    pub body: Vec<u8>,
}

/// The synthetic web.
#[derive(Debug)]
pub struct SimWeb {
    seed: u64,
    faults: bool,
}

impl SimWeb {
    pub fn new(seed: u64) -> Self {
        Self { seed, faults: true }
    }

    /// With faults off, every site is healthy and every request succeeds.
    pub fn set_faults(&mut self, faults: bool) {
        self.faults = faults;
    }

    /// How long a request takes, and what it returns.
    pub fn get(
        &self,
        url: &str,
        now: Timestamp,
        rng: &mut Prng,
    ) -> (Duration, Result<Page, FetchError>) {
        let latency = Duration::from_millis(rng.range(20..2_000));
        if self.faults
            && let Some(fault) = network_fault(rng)
        {
            let (latency, result) = fault;
            return (latency, result.map(|body| Page { served_from: url.to_owned(), body }));
        }
        let page = self.serve(url, now);
        if self.faults && rng.chance(3) {
            let damaged = page.map(|page| Page { body: damaged(page.body, rng), ..page });
            return (latency, damaged);
        }
        (latency, page)
    }

    fn serve(&self, url: &str, now: Timestamp) -> Result<Page, FetchError> {
        let path = url.split_once("://").map_or(url, |(_, rest)| rest);
        let host = path.split('/').next().unwrap_or_default();
        let is_root = path.trim_end_matches('/') == host;
        // `homeN.example` redirects its root to `www.homeN.example` and has no
        // other pages, like many real sites: a feed link on the page only
        // works resolved against the URL after the redirect.
        if host.starts_with("home") {
            if !is_root {
                return Err(FetchError::Status(404));
            }
            let served_from = format!("https://www.{host}/");
            return Ok(Page { served_from, body: home_page(host).into_bytes() });
        }
        if host.starts_with("www.home") && is_root {
            return Ok(Page { served_from: url.to_owned(), body: home_page(host).into_bytes() });
        }
        self.serve_feed(path, host, now).map(|body| Page { served_from: url.to_owned(), body })
    }

    fn serve_feed(&self, path: &str, host: &str, now: Timestamp) -> Result<Vec<u8>, FetchError> {
        if path.starts_with("hnrss.org/") || host == "news.ycombinator.com" {
            return Ok(hn_feed(self.seed, path, now).into_bytes());
        }
        let mut profile = self.profile(path);
        if host.ends_with("substack.com") || host.starts_with("substack") {
            profile.format = Format::Rss;
        }
        if !self.faults && matches!(profile.format, Format::Broken | Format::Missing) {
            profile.format = Format::Rss;
        }
        match profile.format {
            Format::Missing => Err(FetchError::Status(404)),
            Format::Broken => {
                Ok(b"<?xml version=\"1.0\"?><rss><channel><item><title>oops".to_vec())
            }
            Format::Rss | Format::Atom | Format::Json => {
                let is_substack = host.ends_with("substack.com") || host.starts_with("substack");
                Ok(feed(&profile, host, is_substack, now).into_bytes())
            }
        }
    }

    fn profile(&self, path: &str) -> Profile {
        let rng_seed = fnv1a(&[&self.seed.to_le_bytes(), path.as_bytes()]);
        let mut rng = Prng::new(rng_seed);
        let format = *rng.pick(&[
            Format::Rss,
            Format::Rss,
            Format::Rss,
            Format::Atom,
            Format::Atom,
            Format::Json,
            Format::Broken,
            Format::Missing,
        ]);
        Profile {
            format,
            period: rng.range(HOUR..3 * DAY),
            listed: rng.range(3..140),
            edits: rng.chance(30),
            guids: rng.chance(80),
            dates: rng.chance(85),
            future_dates: rng.chance(10),
            duplicate_guids: rng.chance(10),
            rng_seed,
        }
    }
}

fn network_fault(rng: &mut Prng) -> Option<(Duration, Result<Vec<u8>, FetchError>)> {
    let roll = rng.range(0..1000);
    let fault = match roll {
        0..50 => (
            Duration::from_millis(rng.range(1..500)),
            Err(FetchError::Network("connection reset".into())),
        ),
        50..80 => (buffer_core::limits::FETCH_TIMEOUT, Err(FetchError::Timeout)),
        80..110 => (
            Duration::from_millis(rng.range(20..500)),
            Err(FetchError::Status(*rng.pick(&[429, 500, 503]))),
        ),
        110..115 => (Duration::from_millis(900), Ok(vec![b'x'; FEED_BYTES_MAX + 1])),
        _ => return None,
    };
    Some(fault)
}

/// Truncates or scribbles over a body, like a broken proxy would.
fn damaged(mut bytes: Vec<u8>, rng: &mut Prng) -> Vec<u8> {
    if bytes.is_empty() {
        return bytes;
    }
    if rng.chance(50) {
        bytes.truncate(rng.index(bytes.len()));
    } else {
        for _ in 0..rng.range(1..16) {
            let at = rng.index(bytes.len());
            bytes[at] = u8::try_from(rng.range(0..256)).unwrap_or(0);
        }
    }
    bytes
}

fn home_page(host: &str) -> String {
    format!(
        "<!DOCTYPE html><html><head><title>{host}</title>\
         <link rel=\"alternate\" type=\"application/rss+xml\" href=\"/feed.xml\"></head>\
         <body><p>Welcome to {host}</p></body></html>"
    )
}

struct Post {
    guid: Option<String>,
    link: String,
    title: String,
    published: Option<Timestamp>,
    html: String,
}

fn posts(profile: &Profile, host: &str, now: Timestamp) -> Vec<Post> {
    let base = SIM_EPOCH.0.saturating_sub(200 * profile.period);
    let latest = now.0.saturating_sub(base) / profile.period;
    let first = latest.saturating_sub(profile.listed - 1);
    (first..=latest)
        .rev()
        .map(|index| {
            let revision = if profile.edits && index % 7 == 0 { now.0 / (6 * HOUR) } else { 0 };
            let mut rng = Prng::new(fnv1a(&[
                &profile.rng_seed.to_le_bytes(),
                &index.to_le_bytes(),
                &revision.to_le_bytes(),
            ]));
            let guid_index =
                if profile.duplicate_guids && index % 5 == 0 { index + 1 } else { index };
            let mut published = Timestamp(base + index * profile.period);
            if profile.future_dates && index % 4 == 0 {
                published = published.plus(Duration::from_millis(365 * DAY));
            }
            Post {
                guid: profile.guids.then(|| format!("tag:{host},post-{guid_index}")),
                link: format!("https://{host}/posts/{index}"),
                title: title(&mut rng, index),
                published: profile.dates.then_some(published),
                html: article_html(&mut rng),
            }
        })
        .collect()
}

fn feed(profile: &Profile, host: &str, is_substack: bool, now: Timestamp) -> String {
    let posts = posts(profile, host, now);
    match profile.format {
        Format::Atom => atom(host, &posts),
        Format::Json => json_feed(host, &posts),
        Format::Rss | Format::Broken | Format::Missing => rss(host, is_substack, &posts),
    }
}

fn rss(host: &str, is_substack: bool, posts: &[Post]) -> String {
    let mut out = String::new();
    let generator = if is_substack { "<generator>Substack</generator>" } else { "" };
    let _ = write!(
        out,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><rss version=\"2.0\" \
         xmlns:content=\"http://purl.org/rss/1.0/modules/content/\"><channel>\
         <title>{} &amp; friends</title><link>https://{host}/</link>{generator}",
        escape(host)
    );
    for post in posts {
        out.push_str("<item>");
        let _ = write!(
            out,
            "<title>{}</title><link>{}</link>",
            escape(&post.title),
            escape(&post.link)
        );
        if let Some(guid) = &post.guid {
            let _ = write!(out, "<guid isPermaLink=\"false\">{}</guid>", escape(guid));
        }
        if let Some(published) = post.published {
            let _ = write!(out, "<pubDate>{}</pubDate>", rfc2822(published));
        }
        let _ = write!(out, "<content:encoded>{}</content:encoded></item>", escape(&post.html));
    }
    out.push_str("</channel></rss>");
    out
}

fn atom(host: &str, posts: &[Post]) -> String {
    let mut out = String::new();
    let _ = write!(
        out,
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><feed xmlns=\"http://www.w3.org/2005/Atom\">\
         <title type=\"html\">{} &lt;em&gt;blog&lt;/em&gt;</title>\
         <link href=\"https://{host}/\" rel=\"alternate\"/><id>urn:{host}</id>",
        escape(host)
    );
    for post in posts {
        out.push_str("<entry>");
        let _ = write!(out, "<title>{}</title>", escape(&post.title));
        let _ = write!(out, "<link href=\"{}\" rel=\"alternate\"/>", escape(&post.link));
        if let Some(guid) = &post.guid {
            let _ = write!(out, "<id>{}</id>", escape(guid));
        }
        if let Some(published) = post.published {
            let _ = write!(out, "<published>{}</published>", rfc3339(published));
        }
        let _ = write!(out, "<content type=\"html\">{}</content></entry>", escape(&post.html));
    }
    out.push_str("</feed>");
    out
}

fn json_feed(host: &str, posts: &[Post]) -> String {
    let items: Vec<String> = posts
        .iter()
        .map(|post| {
            let mut item = format!(
                "{{\"title\":{},\"url\":{},\"content_html\":{}",
                json(&post.title),
                json(&post.link),
                json(&post.html)
            );
            if let Some(guid) = &post.guid {
                let _ = write!(item, ",\"id\":{}", json(guid));
            }
            if let Some(published) = post.published {
                let _ = write!(item, ",\"date_published\":{}", json(&rfc3339(published)));
            }
            item.push('}');
            item
        })
        .collect();
    format!(
        "{{\"version\":\"https://jsonfeed.org/version/1.1\",\"title\":{},\"home_page_url\":{},\"items\":[{}]}}",
        json(host),
        json(&format!("https://{host}/")),
        items.join(",")
    )
}

/// An hnrss-style listing whose scores grow with time.
fn hn_feed(seed: u64, path: &str, now: Timestamp) -> String {
    let best = path.contains("best");
    let minute = now.0 / 60_000;
    let newest = 40_000_000 + minute / 3;
    let mut out = String::from(
        "<rss version=\"2.0\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><channel>\
         <title>Hacker News: Front Page</title><link>https://news.ycombinator.com/</link>",
    );
    for rank in 0..30 {
        let id = if best { newest - 500 - rank * 7 } else { newest - rank * 3 };
        let mut rng = Prng::new(fnv1a(&[&seed.to_le_bytes(), &id.to_le_bytes()]));
        let posted = Timestamp((id - 40_000_000) * 3 * 60_000);
        let age_minutes = now.0.saturating_sub(posted.0) / 60_000;
        let points = 1 + age_minutes * rng.range(1..5) / 3;
        let comments = age_minutes * rng.range(0..3) / 4;
        let title = title(&mut rng, id);
        let ask = rng.chance(15);
        let article = if ask {
            format!("https://news.ycombinator.com/item?id={id}")
        } else {
            format!("https://example{}.com/story/{id}", id % 13)
        };
        let text =
            if ask { "<p>Asking for a friend: how do you <i>read</i> things?</p><hr>" } else { "" };
        let _ = write!(
            out,
            "<item><title>{}</title><description>{}</description><pubDate>{}</pubDate>\
             <link>{article}</link><dc:creator>user{}</dc:creator>\
             <comments>https://news.ycombinator.com/item?id={id}</comments>\
             <guid isPermaLink=\"false\">https://news.ycombinator.com/item?id={id}</guid></item>",
            escape(&title),
            escape(&format!(
                "{text}<p>Article URL: <a href=\"{article}\">{article}</a></p>\
                 <p>Comments URL: <a href=\"https://news.ycombinator.com/item?id={id}\">link</a></p>\
                 <p>Points: {points}</p><p># Comments: {comments}</p>"
            )),
            rfc2822(posted),
            id % 97,
        );
    }
    out.push_str("</channel></rss>");
    out
}

fn title(rng: &mut Prng, index: u64) -> String {
    let words = [
        "Tiny",
        "compilers",
        "are",
        "the",
        "future",
        "of",
        "café",
        "🚀",
        "AI",
        "<b>bold</b>",
        "&amp;",
        "loss",
        "ريد",
        "大",
    ];
    let count = rng.range(1..12);
    let mut title = (0..count).map(|_| *rng.pick(&words)).collect::<Vec<_>>().join(" ");
    if rng.chance(3) {
        title = "long ".repeat(200);
    }
    if rng.chance(4) {
        // Untitled posts, and posts titled only with punctuation, are shown
        // by the start of their text.
        return (*rng.pick(&["", "-", " – ", "..."])).to_owned();
    }
    let _ = write!(title, " #{index}");
    title
}

/// Article bodies built from fragments that exercise the converter.
fn article_html(rng: &mut Prng) -> String {
    let mut html = String::new();
    if rng.chance(2) {
        // Bigger than ARTICLE_TEXT_BYTES_MAX: must truncate, not grow.
        let paragraph = "<p>All work and no play makes a very long article. </p>";
        return paragraph.repeat(2_500);
    }
    if rng.chance(3) {
        // Nesting far beyond HTML_DEPTH_MAX: must flatten, not recurse.
        let depth = HTML_DEPTH_MAX * 6;
        html.push_str(&"<div><blockquote><ul><li>".repeat(depth / 4));
        html.push_str("deep text");
        html.push_str(&"</li></ul></blockquote></div>".repeat(depth / 4));
    }
    for _ in 0..rng.range(0..14) {
        let fragment = match rng.range(0..16) {
            0 => "<p>Plain paragraph with <a href=\"/relative/link\">a relative link</a>.</p>",
            1 => "<p><strong>Bold <em>and italic</em></strong> then <code>code()</code></p>",
            2 => "<h2>A heading</h2>",
            3 => "<ul><li>one</li><li>two<ul><li>nested</li></ul></li></ul>",
            4 => "<ol start=\"3\"><li><p>first para</p><p>second para</p></li><li>four</li></ol>",
            5 => "<blockquote><p>Quoted <blockquote>twice</blockquote></p></blockquote>",
            6 => "<pre><code>fn main() {\n    println!(\"hi\");\n}</code></pre>",
            7 => "<img src=\"/img.png\" alt=\"an image\"><img alt=\"no source\">",
            8 => "<script>alert('x')</script><style>p{}</style><p>after script</p>",
            9 => "<p>Unclosed <b>bold <i>italic <a href=\"javascript:alert(1)\">bad link",
            10 => "<p>Entities: &lt;tag&gt; &amp;&amp; &quot;quotes&quot; &#x1F600;</p>",
            11 => "<hr><p>   lots    of\n\n   whitespace   </p><br><br>",
            12 => "<table><tr><td>cell a</td><td>cell b</td></tr></table>",
            13 => "<p><a href=\"https://example.com/a\"><p>link around a block</p></a></p>",
            14 => {
                "<div><div><span>nested spans <em>em <strong>strong</strong></em></span></div></div>"
            }
            _ => "<p>العربية and English mixed, 日本語 too.</p>",
        };
        html.push_str(fragment);
    }
    html
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn json(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if u32::from(c) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn instant(timestamp: Timestamp) -> jiff::Timestamp {
    let millis = i64::try_from(timestamp.0).unwrap_or(i64::MAX);
    jiff::Timestamp::from_millisecond(millis).unwrap_or(jiff::Timestamp::UNIX_EPOCH)
}

fn rfc3339(timestamp: Timestamp) -> String {
    instant(timestamp).strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn rfc2822(timestamp: Timestamp) -> String {
    instant(timestamp).strftime("%a, %d %b %Y %H:%M:%S +0000").to_string()
}
