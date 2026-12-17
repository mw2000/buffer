//! Runs the seeds the command line asks for and reports each one.

use std::io::Write as _;
use std::process::ExitCode;
use std::time::Instant;

use buffer_dst::{Args, USAGE};

fn main() -> ExitCode {
    let mut out = std::io::stdout().lock();
    let args = match Args::parse(std::env::args().skip(1).collect()) {
        Ok(args) => args,
        Err(message) => {
            let _ = writeln!(std::io::stderr(), "{message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let started = Instant::now();
    let mut failures = Vec::new();
    for outcome in args.run_seeds() {
        let _ = if let Some(report) = outcome.report {
            writeln!(out, "ok   {report} in {:.2?}", outcome.elapsed)
        } else {
            failures.push(outcome.seed);
            writeln!(
                out,
                "FAIL seed {}: reproduce with `cargo run --release --bin sim -- --seed {} --steps {}`",
                outcome.seed, outcome.seed, args.steps
            )
        };
    }
    failures.sort_unstable();
    let passed = args.seeds - u64::try_from(failures.len()).unwrap_or(0);
    let _ = writeln!(out, "{passed} of {} seeds passed in {:.1?}", args.seeds, started.elapsed());
    if failures.is_empty() {
        return ExitCode::SUCCESS;
    }
    let _ = writeln!(out, "failing seeds: {failures:?}");
    ExitCode::FAILURE
}
