//! Starting the app: the services, the image client, and the window.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use buffer_io::ImageClient;
use gpui::{
    App, AppContext as _, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px,
    size,
};

use crate::{Assets, Quit, Reader, Services};

/// Starts Buffer in a window.
#[derive(Clone, Copy, Debug)]
pub struct Launcher;

impl Launcher {
    /// `$BUFFER_DATA_DIR`, else the platform data dir.
    #[must_use]
    pub fn data_dir() -> PathBuf {
        if let Some(dir) = std::env::var_os("BUFFER_DATA_DIR") {
            return PathBuf::from(dir);
        }
        dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("buffer")
    }

    /// Opens the window on the user's library and runs until it closes.
    /// `launched` is when the process started, for the startup time.
    ///
    /// # Errors
    ///
    /// Fails if the library cannot be read or a thread cannot start.
    pub fn run(launched: Instant) -> Result<(), String> {
        let services = Services::start(Self::data_dir(), launched)?;
        let images = ImageClient::start().map_err(|error| error.to_string())?;
        let application = Application::new().with_assets(Assets).with_http_client(Arc::new(images));
        application.run(move |cx: &mut App| {
            Reader::bind_keys(cx);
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
                titlebar: Some(TitlebarOptions {
                    title: Some("Buffer".into()),
                    ..Default::default()
                }),
                app_id: Some("buffer".to_owned()),
                window_min_size: Some(size(px(900.0), px(500.0))),
                window_background: services.window_background(),
                ..Default::default()
            };
            let opened = cx
                .open_window(options, |window, cx| cx.new(|cx| Reader::new(services, window, cx)));
            if let Err(error) = opened {
                tracing::error!(%error, "could not open the window");
                cx.quit();
            }
            cx.activate(true);
        });
        Ok(())
    }
}
