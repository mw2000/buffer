//! Fuzzes the targets the command line names, or replays one saved input.

use std::io::Write as _;
use std::process::ExitCode;

use buffer_fuzz::{Args, TARGETS, USAGE};

fn main() -> ExitCode {
    match Args::parse(std::env::args().skip(1).collect()) {
        Ok(args) => args.run(),
        Err(message) => {
            let names: Vec<_> = TARGETS.iter().map(|target| target.name).collect();
            let _ =
                writeln!(std::io::stdout(), "{message}\n\n{USAGE}\ntargets: {}", names.join(", "));
            ExitCode::from(2)
        }
    }
}
