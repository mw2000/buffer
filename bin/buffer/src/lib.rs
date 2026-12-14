//! The Buffer app: the GPUI reader window, and the adapters that give the
//! core real time, HTTP, and files. `main` opens it in a window; the e2e
//! suite drives the same window headless.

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
mod theme;
mod view;

use std::path::PathBuf;
use std::time::Instant;

use buffer_core::engine::Engine;
use buffer_core::journal::Journal;
use buffer_core::time::Clock as _;
use gpui::WindowBackgroundAppearance;

pub use crate::assets::Assets;
use crate::backdrop::Backdrop;
use crate::clock::SystemClock;
pub use crate::fetcher::HttpFetcher;
use crate::frames::Frames;
pub use crate::images::ImageClient;
pub use crate::reader::{Quit, Reader, bind_keys};
pub use crate::storage::FsDisk;
use crate::storage::Persistence;

/// The reader's engine and the threads behind it, started on a data
/// directory before any window exists.
pub struct Services {
    engine: Engine,
    fetcher: HttpFetcher,
    persistence: Persistence,
    /// Fires whenever a fetch completes.
    wake: flume::Receiver<()>,
    frames: Frames,
    backdrop: Backdrop,
}

impl Services {
    /// Recovers the library in `dir` and starts the fetch and persistence
    /// threads. `launched` is when the process started, for the startup time.
    ///
    /// # Errors
    ///
    /// Fails if the library cannot be read or a thread cannot start.
    pub fn start(dir: PathBuf, launched: Instant) -> Result<Self, String> {
        let shown = dir.display().to_string();
        let disk = FsDisk::open(dir).map_err(|error| format!("{shown}: {error}"))?;
        let (journal, _recovery) = Journal::open(disk).map_err(|error| error.to_string())?;
        let clock = SystemClock::default();
        let engine = Engine::new(journal.replica().clone(), clock::seed(), clock.now());
        let persistence = Persistence::start(journal).map_err(|error| error.to_string())?;
        let (wake_sender, wake) = flume::bounded::<()>(1);
        let fetcher = HttpFetcher::start(&wake_sender).map_err(|error| error.to_string())?;
        let frames = Frames::new(launched);
        Ok(Self { engine, fetcher, persistence, wake, frames, backdrop: Backdrop::detect() })
    }

    /// The window background the desktop supports: blurred or opaque.
    #[must_use]
    pub fn window_background(&self) -> WindowBackgroundAppearance {
        self.backdrop.window_background()
    }
}
