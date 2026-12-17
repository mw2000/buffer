//! The reader window, run headless on GPUI's test platform and driven by
//! simulated keystrokes, the way a user drives it.
//!
//! The window's fetcher and persistence are the app's real threads, so
//! waiting means real time: sleep, then let GPUI run what woke up.

use std::time::{Duration, Instant};

use buffer_library::{Library, View};
use buffer_ui::{Reader, Services};
use gpui::{AnyWindowHandle, TestAppContext, WindowHandle};

use crate::{SETTLE_TIMEOUT, Scenarios, Server, Stack};

/// How long to sleep between looks at the window while waiting.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

impl Scenarios {
    /// Add Feed from the keyboard, wait for the feed, then read and star its
    /// first entry; the changes must reach the disk.
    ///
    /// # Errors
    ///
    /// Describes the first thing that did not hold.
    pub fn add_feed_by_keyboard(server: &Server) -> Result<(), String> {
        let dir = Stack::scratch_dir("window")?;
        let services = Services::start(dir.clone(), Instant::now())?;
        let mut cx = TestAppContext::single();
        cx.update(Reader::bind_keys);
        let reader = cx.add_window(|window, cx| Reader::new(services, window, cx));
        let window: AnyWindowHandle = reader.into();

        cx.simulate_keystrokes(window, "ctrl-n");
        cx.simulate_input(window, &server.url("/rss.xml"));
        cx.simulate_keystrokes(window, "enter");
        Self::wait_for(&mut cx, reader, |library| {
            library.sources().any(|source| source.last_success.is_some())
        })?;
        let listed =
            Self::read(&cx, reader, |library| library.entries_in(View::All, Stack::now()).len())?;
        Self::ensure(listed == 3, || format!("{listed} entries after adding the feed"))?;

        // The new feed is selected; `j` opens its first entry, `s` stars it.
        cx.simulate_keystrokes(window, "j s");
        let (read_count, starred) = Self::read(&cx, reader, |library| {
            let read = library.entries().filter(|entry| entry.read).count();
            let starred = library.entries().filter(|entry| entry.starred && entry.read).count();
            (read, starred)
        })?;
        Self::ensure(read_count == 1 && starred == 1, || {
            format!("{read_count} read and {starred} read-and-starred after `j s`")
        })?;
        let shown = Self::read(&cx, reader, Library::clone)?;

        // Quitting flushes the persistence thread; the disk must match the window.
        cx.quit();
        let (journal, _) = Stack::open_journal(&dir)?;
        Self::ensure(journal.replica() == &shown, || {
            "the disk does not match the window".to_owned()
        })
    }

    fn read<R>(
        cx: &TestAppContext,
        reader: WindowHandle<Reader>,
        look: impl FnOnce(&Library) -> R,
    ) -> Result<R, String> {
        cx.read(|app| reader.read(app).map(|reader| look(reader.library())))
            .map_err(|error| error.to_string())
    }

    fn wait_for(
        cx: &mut TestAppContext,
        reader: WindowHandle<Reader>,
        done: impl Fn(&Library) -> bool,
    ) -> Result<(), String> {
        let deadline = Instant::now() + SETTLE_TIMEOUT;
        while Instant::now() < deadline {
            cx.run_until_parked();
            if Self::read(cx, reader, &done)? {
                return Ok(());
            }
            std::thread::sleep(POLL_INTERVAL);
        }
        Err(format!("gave up after {SETTLE_TIMEOUT:?}"))
    }
}
