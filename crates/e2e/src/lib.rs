#![doc = include_str!("../README.md")]

mod scenarios;
pub use scenarios::Scenarios;

mod server;
pub use server::{Response, Server};

mod stack;
pub use stack::{SETTLE_TIMEOUT, Stack};

mod suite;
pub use suite::{Scenario, Suite};

mod window;
