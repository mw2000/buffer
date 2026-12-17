//! Runs the end-to-end scenarios whose name contains the first argument.

use std::process::ExitCode;

use buffer_e2e::Suite;

fn main() -> ExitCode {
    Suite::run(&std::env::args().nth(1).unwrap_or_default())
}
