//! A fixture web server on 127.0.0.1, so no check ever touches the internet.
//!
//! It answers one request per connection, in order, and closes it; feeds
//! are small, so serving serially keeps the server trivially correct.

use std::collections::BTreeMap;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use buffer_model::FEED_BYTES_MAX;

/// Longest request line or header the server reads.
const LINE_BYTES_MAX: usize = 8 * 1024;
/// Most header lines the server reads per request.
const HEADERS_MAX: usize = 64;
/// How long a client may take to send its request.
const READ_TIMEOUT: Duration = Duration::from_secs(5);

/// A running fixture server. It lives until the process exits.
#[derive(Clone, Debug)]
pub struct Server {
    /// `http://127.0.0.1:<port>`, with no trailing slash.
    pub base: String,
    hits: Arc<Mutex<BTreeMap<String, u32>>>,
}

impl Server {
    /// Binds an ephemeral port and serves from a background thread.
    ///
    /// # Errors
    ///
    /// Fails if no local port can be bound or the thread cannot start.
    pub fn start() -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let base = format!("http://{}", listener.local_addr()?);
        let server = Self { base, hits: Arc::default() };
        let serving = server.clone();
        std::thread::Builder::new().name("fixture-server".to_owned()).spawn(move || {
            for stream in listener.incoming().flatten() {
                serving.answer(stream);
            }
        })?;
        Ok(server)
    }

    /// The absolute URL of `path`.
    #[must_use]
    pub fn url(&self, path: &str) -> String {
        assert!(path.starts_with('/'), "fixture paths are absolute: {path}");
        format!("{}{path}", self.base)
    }

    /// How many requests `path` has received.
    #[must_use]
    pub fn hits(&self, path: &str) -> u32 {
        self.hits.lock().map_or(0, |hits| hits.get(path).copied().unwrap_or(0))
    }

    fn answer(&self, stream: TcpStream) {
        let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
        let Some(path) = Self::read_request_path(&stream) else { return };
        if let Ok(mut hits) = self.hits.lock() {
            *hits.entry(path.clone()).or_insert(0) += 1;
        }
        let response = self.route(&path);
        let mut stream = stream;
        let _ = Self::write_response(&mut stream, &response);
    }

    /// The body `path` serves, as a client would receive it.
    #[must_use]
    pub fn body(&self, path: &str) -> Vec<u8> {
        self.route(path).body
    }

    fn route(&self, path: &str) -> Response {
        let fixture = |content_type, body: &str| Response {
            status: "200 OK",
            content_type,
            location: None,
            body: body.replace("{base}", &self.base).into_bytes(),
        };
        match path {
            "/rss.xml" => fixture("application/rss+xml", include_str!("../fixtures/rss.xml")),
            "/atom.xml" => fixture("application/atom+xml", include_str!("../fixtures/atom.xml")),
            "/feed.json" => fixture("application/feed+json", include_str!("../fixtures/feed.json")),
            "/blog" => fixture("text/html", include_str!("../fixtures/blog.html")),
            "/blog/feed.xml" => {
                fixture("application/rss+xml", include_str!("../fixtures/blog-feed.xml"))
            }
            "/subscriptions.opml" => {
                fixture("text/x-opml", include_str!("../fixtures/subscriptions.opml"))
            }
            "/garbage" => fixture("text/plain", "this is not a feed, and links to none"),
            "/huge" => Response {
                status: "200 OK",
                content_type: "application/rss+xml",
                location: None,
                body: vec![b' '; FEED_BYTES_MAX + 1],
            },
            "/loop" => Response {
                status: "302 Found",
                content_type: "text/plain",
                location: Some("/loop"),
                body: Vec::new(),
            },
            _ => Response {
                status: "404 Not Found",
                content_type: "text/plain",
                location: None,
                body: b"not found".to_vec(),
            },
        }
    }
}

/// A canned HTTP response.
#[derive(Debug)]
pub struct Response {
    /// Status line after the version, such as `200 OK`.
    pub status: &'static str,
    /// The `Content-Type` header.
    pub content_type: &'static str,
    /// The `Location` header of a redirect.
    pub location: Option<&'static str>,
    /// The body.
    pub body: Vec<u8>,
}

impl Server {
    /// Reads one request's headers and returns its path, or `None` if the
    /// request is malformed or exceeds the server's bounds.
    fn read_request_path(stream: &TcpStream) -> Option<String> {
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        Self::read_line(&mut reader, &mut line)?;
        let path = line.split_whitespace().nth(1)?.to_owned();
        for _ in 0..HEADERS_MAX {
            line.clear();
            Self::read_line(&mut reader, &mut line)?;
            if line.trim_end().is_empty() {
                return Some(path);
            }
        }
        None
    }

    /// Reads one line of at most [`LINE_BYTES_MAX`] bytes; `None` at end of
    /// stream, on error, or if the line is longer.
    fn read_line(reader: &mut BufReader<&TcpStream>, line: &mut String) -> Option<()> {
        let limit = u64::try_from(LINE_BYTES_MAX).unwrap_or(u64::MAX);
        let read = reader.by_ref().take(limit).read_line(line).ok()?;
        (read > 0 && line.ends_with('\n')).then_some(())
    }

    fn write_response(stream: &mut TcpStream, response: &Response) -> std::io::Result<()> {
        let mut head = format!(
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
            response.status,
            response.content_type,
            response.body.len(),
        );
        if let Some(location) = response.location {
            head.push_str("Location: ");
            head.push_str(location);
            head.push_str("\r\n");
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes())?;
        stream.write_all(&response.body)?;
        stream.flush()
    }
}
