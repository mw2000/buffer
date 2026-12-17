#![doc = include_str!("../README.md")]

use std::io::Write as _;
use std::process::ExitCode;
use std::time::Instant;

use buffer_io::Telemetry;
use buffer_ui::Launcher;

fn main() -> ExitCode {
    let launched = Instant::now();
    let telemetry = Telemetry::init();
    let result = Launcher::run(launched);
    telemetry.shutdown();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            tracing::error!("{message}");
            // The window never opened, and logging may be filtered off:
            // stderr is all the user has.
            let _ = writeln!(std::io::stderr(), "buffer: {message}");
            ExitCode::FAILURE
        }
    }
}
