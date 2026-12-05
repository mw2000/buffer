//! Deterministic simulation testing for Buffer.
//!
//! ```text
//! cargo run --release --bin sim                       # one random seed
//! cargo run --release --bin sim -- --seed 42          # reproduce a seed
//! cargo run --release --bin sim -- --seeds 200        # sweep seeds 0..200
//! cargo run --release --bin sim -- --seed 7 --seeds 50 --steps 5000 --jobs 2
//! ```
//!
//! Seeds run in parallel (`--jobs`, default: one per core). Exit status is
//! non-zero if any seed fails; each failure prints the command that
//! reproduces it.
//!
//! A seed fully determines a run: the web's content and faults, the disk's
//! faults and crashes, and the user's actions. A failing seed always fails
//! the same way, at the same step.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "the simulator reports to the terminal"
)]
#![allow(unreachable_pub, reason = "binary-internal modules")]
#![allow(missing_docs, reason = "binary-internal modules are documented at module level")]

mod disk;
mod network;
mod simulation;
mod web;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use simulation::{Options, Report};

/// Steps per seed unless `--steps` says otherwise.
const STEPS_DEFAULT: u64 = 1_000;
/// Upper bounds on the flags, to keep runs finite.
const SEEDS_MAX: u64 = 1_000_000;
const STEPS_MAX: u64 = 10_000_000;
const JOBS_MAX: u64 = 64;

struct Args {
    first_seed: u64,
    seeds: u64,
    steps: u64,
    jobs: u64,
}

/// The outcome of one seed; `None` if it failed an invariant.
struct Outcome {
    seed: u64,
    report: Option<Report>,
    elapsed: Duration,
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1).collect()) {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}\n\nusage: sim [--seed N] [--seeds COUNT] [--steps N] [--jobs N]");
            return ExitCode::from(2);
        }
    };
    let started = Instant::now();
    let mut failures = Vec::new();
    for outcome in run_seeds(&args) {
        if let Some(report) = outcome.report {
            println!("ok   {report} in {:.2?}", outcome.elapsed);
        } else {
            println!(
                "FAIL seed {}: reproduce with \
                 `cargo run --release --bin sim -- --seed {} --steps {}`",
                outcome.seed, outcome.seed, args.steps
            );
            failures.push(outcome.seed);
        }
    }
    failures.sort_unstable();
    println!(
        "{} of {} seeds passed in {:.1?}",
        args.seeds - u64::try_from(failures.len()).unwrap_or(0),
        args.seeds,
        started.elapsed()
    );
    if failures.is_empty() {
        ExitCode::SUCCESS
    } else {
        println!("failing seeds: {failures:?}");
        ExitCode::FAILURE
    }
}

/// Runs every seed on `args.jobs` worker threads, yielding outcomes as they
/// finish. Seeds share nothing, so parallelism cannot change any run.
fn run_seeds(args: &Args) -> impl Iterator<Item = Outcome> {
    let (sender, receiver) = mpsc::sync_channel::<Outcome>(usize::try_from(JOBS_MAX).unwrap_or(1));
    let next = std::sync::Arc::new(AtomicU64::new(0));
    for _ in 0..args.jobs.min(args.seeds) {
        let (sender, next) = (sender.clone(), std::sync::Arc::clone(&next));
        let (first_seed, seeds, steps) = (args.first_seed, args.seeds, args.steps);
        std::thread::spawn(move || {
            loop {
                let offset = next.fetch_add(1, Ordering::Relaxed);
                if offset >= seeds {
                    return;
                }
                let seed = first_seed.wrapping_add(offset);
                let started = Instant::now();
                let report =
                    catch_unwind(AssertUnwindSafe(|| simulation::run(Options { seed, steps })))
                        .ok();
                let outcome = Outcome { seed, report, elapsed: started.elapsed() };
                if sender.send(outcome).is_err() {
                    return;
                }
            }
        });
    }
    receiver.into_iter()
}

fn parse_args(args: Vec<String>) -> Result<Args, String> {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    let jobs = u64::try_from(cores).unwrap_or(1).min(JOBS_MAX);
    let mut parsed = Args { first_seed: random_seed(), seeds: 1, steps: STEPS_DEFAULT, jobs };
    let mut sweep_requested = false;
    let mut seed_chosen = false;
    let mut iter = args.into_iter();
    while let Some(flag) = iter.next() {
        let value = iter.next().ok_or_else(|| format!("{flag} needs a value"))?;
        let number: u64 = value.parse().map_err(|_| format!("{flag}: not a number: {value}"))?;
        match flag.as_str() {
            "--seed" => {
                parsed.first_seed = number;
                seed_chosen = true;
            }
            "--seeds" if (1..=SEEDS_MAX).contains(&number) => {
                parsed.seeds = number;
                sweep_requested = true;
            }
            "--steps" if (1..=STEPS_MAX).contains(&number) => parsed.steps = number,
            "--jobs" if (1..=JOBS_MAX).contains(&number) => parsed.jobs = number,
            _ => return Err(format!("unknown flag or value out of range: {flag} {value}")),
        }
    }
    if sweep_requested && !seed_chosen {
        parsed.first_seed = 0; // Sweeps are reproducible from zero by default.
    }
    Ok(parsed)
}

fn random_seed() -> u64 {
    let nanos =
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_nanos());
    u64::try_from(nanos % u128::from(u64::MAX)).unwrap_or(0)
}
