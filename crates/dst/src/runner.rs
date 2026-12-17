//! The command line: which seeds to run, and running them in parallel.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::{Options, Report, Simulation};

/// Steps per seed unless `--steps` says otherwise.
const STEPS_DEFAULT: u64 = 1_000;
/// Upper bounds on the flags, to keep runs finite.
const SEEDS_MAX: u64 = 1_000_000;
const STEPS_MAX: u64 = 10_000_000;
const JOBS_MAX: u64 = 64;

/// The usage line printed with a bad flag.
pub const USAGE: &str = "usage: sim [--seed N] [--seeds COUNT] [--steps N] [--jobs N]";

/// What to run, from the command line.
#[derive(Clone, Copy, Debug)]
pub struct Args {
    /// The first seed.
    pub first_seed: u64,
    /// How many consecutive seeds to run.
    pub seeds: u64,
    /// Steps per seed.
    pub steps: u64,
    /// Seeds run at once.
    pub jobs: u64,
}

/// The outcome of one seed; `report` is `None` if it failed an invariant.
#[derive(Debug)]
pub struct Outcome {
    /// The seed run.
    pub seed: u64,
    /// What the run did, if it passed.
    pub report: Option<Report>,
    /// How long it took.
    pub elapsed: Duration,
}

impl Args {
    /// Parses the flags after the program name.
    ///
    /// # Errors
    ///
    /// Describes an unknown flag, a missing value, or one out of range.
    pub fn parse(args: Vec<String>) -> Result<Self, String> {
        let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        let jobs = u64::try_from(cores).unwrap_or(1).min(JOBS_MAX);
        let mut parsed =
            Self { first_seed: Self::random_seed(), seeds: 1, steps: STEPS_DEFAULT, jobs };
        let mut sweep_requested = false;
        let mut seed_chosen = false;
        let mut iter = args.into_iter();
        while let Some(flag) = iter.next() {
            let value = iter.next().ok_or_else(|| format!("{flag} needs a value"))?;
            let number: u64 =
                value.parse().map_err(|_| format!("{flag}: not a number: {value}"))?;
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

    /// Runs every seed on `jobs` worker threads, yielding outcomes as they
    /// finish. Seeds share nothing, so parallelism cannot change any run.
    pub fn run_seeds(&self) -> impl Iterator<Item = Outcome> {
        let (sender, receiver) =
            mpsc::sync_channel::<Outcome>(usize::try_from(JOBS_MAX).unwrap_or(1));
        let next = Arc::new(AtomicU64::new(0));
        for _ in 0..self.jobs.min(self.seeds) {
            let (sender, next) = (sender.clone(), Arc::clone(&next));
            let (first_seed, seeds, steps) = (self.first_seed, self.seeds, self.steps);
            std::thread::spawn(move || {
                loop {
                    let offset = next.fetch_add(1, Ordering::Relaxed);
                    if offset >= seeds {
                        return;
                    }
                    let seed = first_seed.wrapping_add(offset);
                    let started = Instant::now();
                    let report =
                        catch_unwind(AssertUnwindSafe(|| Simulation::run(Options { seed, steps })))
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

    fn random_seed() -> u64 {
        let nanos =
            SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_nanos());
        u64::try_from(nanos % u128::from(u64::MAX)).unwrap_or(0)
    }
}
