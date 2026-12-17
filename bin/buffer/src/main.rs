//! Opens Buffer's window on the user's library, with telemetry set up for
//! the life of the process.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Instant;

use buffer_io::images::ImageClient;
use buffer_io::telemetry::Telemetry;
use buffer_ui::{Assets, Quit, Reader, Services, bind_keys};
use gpui::{
    App, AppContext as _, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px,
    size,
};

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

/// `$BUFFER_DATA_DIR`, else the platform data dir.
fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("BUFFER_DATA_DIR") {
        return PathBuf::from(dir);
    }
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("buffer")
}

fn run(launched: Instant) -> Result<(), String> {
    let services = Services::start(data_dir(), launched)?;
    let images = ImageClient::start().map_err(|error| error.to_string())?;
    let application = Application::new().with_assets(Assets).with_http_client(Arc::new(images));
    application.run(move |cx: &mut App| {
        bind_keys(cx);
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
            window_background: services.window_background(),
            ..Default::default()
        };
        let opened =
            cx.open_window(options, |window, cx| cx.new(|cx| Reader::new(services, window, cx)));
        if let Err(error) = opened {
            tracing::error!(%error, "could not open the window");
            cx.quit();
        }
        cx.activate(true);
    });
    Ok(())
}
