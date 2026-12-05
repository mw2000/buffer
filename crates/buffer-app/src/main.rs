//! Buffer: a keyboard-first RSS reader built on GPUI.
//!
//! `main` wires the deterministic core (`buffer-core`) to real adapters:
//! the system clock, HTTP worker threads, and files with fsync. See the
//! README for the architecture.

#![allow(unreachable_pub, reason = "a binary exports nothing; `pub` marks module interfaces")]

mod assets;
mod backdrop;
mod clock;
mod fetcher;
mod frames;
mod glass;
mod images;
mod menus;
mod overlays;
mod reader;
mod rich_text;
mod sheets;
mod storage;
mod telemetry;
mod theme;
mod view;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use buffer_core::engine::Engine;
use buffer_core::journal::Journal;
use buffer_core::time::Clock as _;
use gpui::{
    App, AppContext as _, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px,
    size,
};

use crate::assets::Assets;
use crate::backdrop::Backdrop;
use crate::clock::SystemClock;
use crate::fetcher::HttpFetcher;
use crate::frames::Frames;
use crate::images::ImageClient;
use crate::reader::{Quit, Reader};
use crate::storage::{FsDisk, Persistence};
use crate::telemetry::Telemetry;

fn main() -> ExitCode {
    let launched = Instant::now();
    let telemetry = Telemetry::init();
    let result = run(launched);
    telemetry.shutdown();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            tracing::error!("{message}");
            #[allow(
                clippy::print_stderr,
                reason = "the window never opened; stderr is all we have"
            )]
            {
                eprintln!("buffer: {message}");
            }
            ExitCode::FAILURE
        }
    }
}

/// Where the library lives: `$BUFFER_DATA_DIR`, else the platform data dir.
fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("BUFFER_DATA_DIR") {
        return PathBuf::from(dir);
    }
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("buffer")
}

fn run(launched: Instant) -> Result<(), String> {
    let dir = data_dir();
    let disk = FsDisk::open(dir.clone()).map_err(|error| format!("{}: {error}", dir.display()))?;
    let (journal, _recovery) = Journal::open(disk).map_err(|error| error.to_string())?;

    // A first launch starts with no subscriptions; the window offers to add
    // a feed or import an OPML file.
    let clock = SystemClock::default();
    let engine = Engine::new(journal.replica().clone(), clock::seed(), clock.now());

    let persistence = Persistence::start(journal).map_err(|error| error.to_string())?;
    let (wake_sender, wake) = flume::bounded::<()>(1);
    let fetcher = HttpFetcher::start(&wake_sender).map_err(|error| error.to_string())?;
    let backdrop = Backdrop::detect();
    let images = ImageClient::start().map_err(|error| error.to_string())?;

    let application = Application::new().with_assets(Assets).with_http_client(Arc::new(images));
    application.run(move |cx: &mut App| {
        cx.set_global(backdrop);
        reader::bind_keys(cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1320.0), px(860.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions { title: Some("Buffer".into()), ..Default::default() }),
            app_id: Some("buffer".to_owned()),
            window_min_size: Some(size(px(900.0), px(500.0))),
            window_background: backdrop.window_background(),
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            let frames = Frames::new(launched);
            cx.new(|cx| Reader::new(engine, fetcher, persistence, wake, frames, window, cx))
        });
        if let Err(error) = opened {
            tracing::error!(%error, "could not open the window");
            cx.quit();
        }
        cx.activate(true);
    });
    Ok(())
}
