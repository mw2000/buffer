//! Image downloads for GPUI's `img()`: favicons and pictures in articles.
//!
//! GPUI loads image URLs through the app's [`HttpClient`] and decodes them on
//! its background executor. This client hands each download to a small pool
//! of blocking worker threads over a bounded queue, so pictures share no
//! threads with feed fetches and never touch the UI thread.

use buffer_core::library::Source;
use buffer_core::limits::{
    FETCH_REDIRECTS_MAX, FETCH_TIMEOUT, IMAGE_BYTES_MAX, IMAGE_FETCH_INFLIGHT_MAX, IMAGE_QUEUE_MAX,
};
use buffer_core::source::SourceKind;
use futures::FutureExt as _;
use futures::channel::oneshot;
use futures::future::BoxFuture;
use gpui::SharedString;
use gpui::http_client::{
    AsyncBody, HttpClient, Request, Response, Result, Url, anyhow, http::HeaderValue,
};

const USER_AGENT: &str =
    concat!("Buffer/", env!("CARGO_PKG_VERSION"), " (+https://github.com/mw2000/buffer)");

/// One download for a worker; the reply carries the body or why it failed.
struct Download {
    url: String,
    reply: oneshot::Sender<Result<Vec<u8>, String>>,
}

/// The [`HttpClient`] GPUI uses to load images.
pub struct ImageClient {
    downloads: flume::Sender<Download>,
}

impl ImageClient {
    /// Starts the download workers.
    pub fn start() -> std::io::Result<Self> {
        let (downloads, queue) = flume::bounded::<Download>(IMAGE_QUEUE_MAX);
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(FETCH_TIMEOUT))
            .max_redirects(FETCH_REDIRECTS_MAX)
            .user_agent(USER_AGENT)
            .build()
            .into();
        for index in 0..IMAGE_FETCH_INFLIGHT_MAX {
            let agent = agent.clone();
            let queue = queue.clone();
            std::thread::Builder::new()
                .name(format!("image-{index}"))
                .spawn(move || work(&agent, &queue))?;
        }
        Ok(Self { downloads })
    }
}

fn work(agent: &ureq::Agent, queue: &flume::Receiver<Download>) {
    for download in queue {
        let body = fetch(agent, &download.url);
        let _ = download.reply.send(body); // The image may no longer be wanted.
    }
}

#[tracing::instrument(name = "image.fetch", level = "debug", skip(agent))]
fn fetch(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, String> {
    let limit = u64::try_from(IMAGE_BYTES_MAX).unwrap_or(u64::MAX);
    let mut response = agent.get(url).call().map_err(|error| error.to_string())?;
    let body = response.body_mut().with_config().limit(limit).read_to_vec();
    let body = body.map_err(|error| error.to_string())?;
    assert!(body.len() <= IMAGE_BYTES_MAX);
    Ok(body)
}

impl HttpClient for ImageClient {
    fn type_name(&self) -> &'static str {
        "buffer::ImageClient"
    }

    fn user_agent(&self) -> Option<&HeaderValue> {
        None
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(&self, request: Request<AsyncBody>) -> BoxFuture<'static, Result<Response<AsyncBody>>> {
        let url = request.uri().to_string();
        let downloads = self.downloads.clone();
        async move {
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return Err(anyhow!("not a web URL: {url}"));
            }
            let (reply, body) = oneshot::channel();
            downloads
                .send_async(Download { url, reply })
                .await
                .map_err(|_| anyhow!("image workers stopped"))?;
            let body = body.await?.map_err(|error| anyhow!(error))?;
            Ok(Response::builder().status(200).body(AsyncBody::from(body))?)
        }
        .boxed()
    }
}

/// The site's own `/favicon.ico`. Asking the site, not a favicon service,
/// keeps the reading list private.
pub fn favicon_url(source: &Source) -> Option<SharedString> {
    let site = match &source.kind {
        SourceKind::HackerNews { .. } => "https://news.ycombinator.com".to_owned(),
        kind => source.site_url.clone().unwrap_or_else(|| kind.feed_url()),
    };
    let (scheme, rest) = site.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next().filter(|host| !host.is_empty())?;
    Some(format!("{scheme}://{host}/favicon.ico").into())
}
