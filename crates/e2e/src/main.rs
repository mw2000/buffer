//! End-to-end checks for Buffer: the real app stack (HTTP fetcher, ingest,
//! journal on real files, and the GPUI reader window run headless) against
//! fixture feeds served from 127.0.0.1. Nothing touches the internet.
//!
//! `cargo run -p buffer-e2e` runs every scenario and exits non-zero if any
//! fails; `cargo run -p buffer-e2e -- <name>` runs the ones whose name
//! contains `<name>`.

mod scenarios;
mod server;
mod stack;
mod window;

use std::io::Write as _;
use std::process::ExitCode;
use std::time::Instant;

use crate::server::Server;

/// A check that ran: its name, and why it failed if it did.
type Scenario = fn(&Server) -> Result<(), String>;

const SCENARIOS: &[(&str, Scenario)] = &[
    ("formats: RSS, Atom, and JSON feeds ingest", scenarios::formats),
    ("refresh: an unchanged feed changes nothing", scenarios::refresh),
    ("discovery: a web page leads to its feed", scenarios::discovery),
    ("failures: bad feeds fail cleanly", scenarios::failures),
    ("opml: import, then export round-trips", scenarios::opml),
    ("recovery: restart, compaction, and a torn tail", scenarios::recovery),
    ("window: add a feed and read it by keyboard", window::add_feed_by_keyboard),
];

fn main() -> ExitCode {
    let filter = std::env::args().nth(1).unwrap_or_default();
    let server = match Server::start() {
        Ok(server) => server,
        Err(error) => return report(&format!("e2e: could not start the fixture server: {error}")),
    };
    let mut failed = 0_usize;
    let mut ran = 0_usize;
    for (name, scenario) in SCENARIOS.iter().filter(|(name, _)| name.contains(&filter)) {
        let started = Instant::now();
        // A panic is an assertion in the stack firing: a failure, not the end.
        let result = std::panic::catch_unwind(|| scenario(&server))
            .unwrap_or_else(|_| Err("panicked; see the message above".to_owned()));
        let elapsed = started.elapsed().as_millis();
        ran += 1;
        match result {
            Ok(()) => say(&format!("ok    {name} ({elapsed} ms)")),
            Err(reason) => {
                failed += 1;
                say(&format!("FAIL  {name} ({elapsed} ms): {reason}"));
            }
        }
    }
    say(&format!("{} of {ran} scenarios passed", ran - failed));
    if failed == 0 && ran > 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

fn say(line: &str) {
    let _ = writeln!(std::io::stdout().lock(), "{line}");
}

fn report(message: &str) -> ExitCode {
    say(message);
    ExitCode::FAILURE
}

/// `Ok` if `condition` holds, else the failure `message`.
pub(crate) fn ensure(condition: bool, message: impl FnOnce() -> String) -> Result<(), String> {
    if condition { Ok(()) } else { Err(message()) }
}
