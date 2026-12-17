//! The list of scenarios, and running the ones the command line names.

use std::io::Write as _;
use std::process::ExitCode;
use std::time::Instant;

use crate::{Scenarios, Server};

/// A check that runs against the fixture server, and why it failed if it did.
pub type Scenario = fn(&Server) -> Result<(), String>;

/// Every scenario, in the order they run.
#[derive(Clone, Copy, Debug)]
pub struct Suite;

impl Suite {
    /// Every scenario with its name.
    pub const SCENARIOS: &[(&str, Scenario)] = &[
        ("formats: RSS, Atom, and JSON feeds ingest", Scenarios::formats),
        ("refresh: an unchanged feed changes nothing", Scenarios::refresh),
        ("discovery: a web page leads to its feed", Scenarios::discovery),
        ("failures: bad feeds fail cleanly", Scenarios::failures),
        ("opml: import, then export round-trips", Scenarios::opml),
        ("recovery: restart, compaction, and a torn tail", Scenarios::recovery),
        ("window: add a feed and read it by keyboard", Scenarios::add_feed_by_keyboard),
    ];

    /// Runs the scenarios whose name contains `filter`, reporting each on
    /// stdout. Fails if any fails, or if none ran.
    pub fn run(filter: &str) -> ExitCode {
        let server = match Server::start() {
            Ok(server) => server,
            Err(error) => {
                Self::say(&format!("e2e: could not start the fixture server: {error}"));
                return ExitCode::FAILURE;
            }
        };
        let mut failed = 0_usize;
        let mut ran = 0_usize;
        for (name, scenario) in Self::SCENARIOS.iter().filter(|(name, _)| name.contains(filter)) {
            let started = Instant::now();
            // A panic is an assertion in the stack firing: a failure, not the end.
            let result = std::panic::catch_unwind(|| scenario(&server))
                .unwrap_or_else(|_| Err("panicked; see the message above".to_owned()));
            let elapsed = started.elapsed().as_millis();
            ran += 1;
            match result {
                Ok(()) => Self::say(&format!("ok    {name} ({elapsed} ms)")),
                Err(reason) => {
                    failed += 1;
                    Self::say(&format!("FAIL  {name} ({elapsed} ms): {reason}"));
                }
            }
        }
        Self::say(&format!("{} of {ran} scenarios passed", ran - failed));
        if failed == 0 && ran > 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
    }

    fn say(line: &str) {
        let _ = writeln!(std::io::stdout().lock(), "{line}");
    }
}
