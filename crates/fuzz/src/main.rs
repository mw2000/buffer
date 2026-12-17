//! Fuzzing for Buffer's untrusted-input paths, on stable Rust.
//!
//! ```text
//! cargo run --release -p buffer-fuzz                              # every target, 10 s each
//! cargo run --release -p buffer-fuzz -- --target feed --seconds 300
//! cargo run --release -p buffer-fuzz -- --seed 7 --iterations 100000
//! cargo run --release -p buffer-fuzz -- --target html --replay target/fuzz/html-7-123.bin
//! ```
//!
//! Each target mutates a corpus of valid inputs with a seeded generator,
//! keeping mutants that produce an outcome it has not seen. Targets run in
//! parallel. A panic, from a check or from the core's own assertions, stops
//! the target, saves the input, and prints the command that replays it.

mod journal;
mod mutate;
mod targets;

use std::cell::RefCell;
use std::collections::HashSet;
use std::io::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use crate::mutate::Mutator;
use crate::targets::{TARGETS, Target};

/// Most inputs kept per target to mutate from.
const CORPUS_MAX: usize = 512;
/// Most outcome shapes remembered per target.
const SHAPES_MAX: usize = 16_384;
/// Bounds on the flags, to keep runs finite.
const SECONDS_MAX: u64 = 24 * 60 * 60;
const ITERATIONS_MAX: u64 = 1_000_000_000;
const SECONDS_DEFAULT: u64 = 10;

struct Args {
    targets: Vec<&'static Target>,
    seed: u64,
    seconds: u64,
    iterations: u64,
    replay: Option<PathBuf>,
}

/// How one target's run ended.
enum Outcome {
    Passed { inputs: u64, corpus: usize, shapes: usize },
    Failed { iteration: u64, message: String, saved: PathBuf },
}

thread_local! {
    /// The message of the last panic on this thread.
    static PANIC: RefCell<String> = const { RefCell::new(String::new()) };
}

fn main() -> ExitCode {
    let args = match parse_args(std::env::args().skip(1).collect()) {
        Ok(args) => args,
        Err(message) => {
            say(&format!(
                "{message}\n\nusage: fuzz [--target NAME] [--seed N] [--seconds N] \
                 [--iterations N] [--replay FILE]\ntargets: {}",
                TARGETS.iter().map(|target| target.name).collect::<Vec<_>>().join(", ")
            ));
            return ExitCode::from(2);
        }
    };
    if let Some(path) = &args.replay {
        return replay(args.targets[0], path);
    }
    std::panic::set_hook(Box::new(|info| {
        PANIC.with(|panic| *panic.borrow_mut() = info.to_string());
    }));
    let outcomes: Vec<(&Target, Outcome)> = std::thread::scope(|scope| {
        let runs: Vec<_> = args
            .targets
            .iter()
            .map(|target| (*target, scope.spawn(|| fuzz(target, &args))))
            .collect();
        runs.into_iter()
            .map(|(target, run)| (target, run.join().expect("fuzz loops catch panics")))
            .collect()
    });
    let mut failed = false;
    for (target, outcome) in outcomes {
        match outcome {
            Outcome::Passed { inputs, corpus, shapes } => say(&format!(
                "ok    {:<10} {inputs} inputs, {shapes} outcome shapes, corpus {corpus}",
                target.name
            )),
            Outcome::Failed { iteration, message, saved } => {
                failed = true;
                say(&format!(
                    "FAIL  {:<10} input {iteration} (seed {}): {message}\n      replay: cargo run \
                     --release -p buffer-fuzz -- --target {} --replay {}",
                    target.name,
                    args.seed,
                    target.name,
                    saved.display()
                ));
            }
        }
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

/// Runs one target until its time or iteration budget is spent, or a check
/// panics.
fn fuzz(target: &Target, args: &Args) -> Outcome {
    let deadline = Instant::now() + Duration::from_secs(args.seconds);
    let mut corpus = (target.seeds)();
    assert!(!corpus.is_empty() && corpus.len() <= CORPUS_MAX);
    let mut shapes = HashSet::new();
    let mut mutator = Mutator::new(args.seed ^ hash_name(target.name), target.dictionary);
    let mut inputs = 0;
    while inputs < args.iterations && Instant::now() < deadline {
        let mut input = mutator.rng().pick(&corpus).clone();
        let other = mutator.rng().pick(&corpus).clone();
        mutator.mutate(&mut input, &other);
        inputs += 1;
        let Ok(shape) = catch_unwind(AssertUnwindSafe(|| (target.check)(&input))) else {
            let message = PANIC.with(|panic| panic.borrow().clone());
            let saved = save(target.name, args.seed, inputs, &input);
            return Outcome::Failed { iteration: inputs, message, saved };
        };
        let novel = shapes.len() < SHAPES_MAX && shapes.insert(shape);
        if novel && corpus.len() < CORPUS_MAX {
            corpus.push(input);
        }
    }
    Outcome::Passed { inputs, corpus: corpus.len(), shapes: shapes.len() }
}

/// Runs one saved input with the default panic hook, for a full backtrace.
fn replay(target: &Target, path: &Path) -> ExitCode {
    match std::fs::read(path) {
        Ok(input) => {
            let shape = (target.check)(&input);
            say(&format!("ok    {} passed {} (shape {shape})", target.name, path.display()));
            ExitCode::SUCCESS
        }
        Err(error) => {
            say(&format!("{}: {error}", path.display()));
            ExitCode::from(2)
        }
    }
}

/// Saves a failing input under `target/fuzz/`.
fn save(target: &str, seed: u64, iteration: u64, input: &[u8]) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fuzz");
    let path = dir.join(format!("{target}-{seed}-{iteration}.bin"));
    if let Err(error) = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, input)) {
        say(&format!("could not save {}: {error}", path.display()));
    }
    path
}

/// Gives each target its own stream from one seed.
fn hash_name(name: &str) -> u64 {
    buffer_model::hash::fnv1a(&[name.as_bytes()])
}

fn parse_args(args: Vec<String>) -> Result<Args, String> {
    let mut parsed = Args {
        targets: TARGETS.iter().collect(),
        seed: 0,
        seconds: SECONDS_DEFAULT,
        iterations: ITERATIONS_MAX,
        replay: None,
    };
    let mut iter = args.into_iter();
    while let Some(flag) = iter.next() {
        let value = iter.next().ok_or_else(|| format!("{flag} needs a value"))?;
        let number = || value.parse::<u64>().map_err(|_| format!("{flag}: not a number: {value}"));
        match flag.as_str() {
            "--target" => {
                let target = TARGETS.iter().find(|target| target.name == value);
                parsed.targets = vec![target.ok_or_else(|| format!("no target {value}"))?];
            }
            "--seed" => parsed.seed = number()?,
            "--seconds" => parsed.seconds = number()?.clamp(1, SECONDS_MAX),
            "--iterations" => parsed.iterations = number()?.clamp(1, ITERATIONS_MAX),
            "--replay" => parsed.replay = Some(PathBuf::from(&value)),
            _ => return Err(format!("unknown flag: {flag}")),
        }
    }
    if parsed.replay.is_some() && parsed.targets.len() != 1 {
        return Err("--replay needs --target".to_owned());
    }
    Ok(parsed)
}

fn say(line: &str) {
    let _ = writeln!(std::io::stdout().lock(), "{line}");
}
