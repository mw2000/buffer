//! OpenTelemetry instruments recorded by the engine.
//!
//! The engine only *records*; the app decides whether and where to export. With
//! no meter provider installed (the default, and always in the simulator),
//! every instrument is a no-op.

use std::sync::OnceLock;

use opentelemetry::global;
use opentelemetry::metrics::Counter;

/// The engine's instruments.
#[derive(Debug)]
pub struct Metrics {
    /// Completed fetches, by `outcome` (`ok`, `error`, `relocated`).
    pub fetches: Counter<u64>,
    /// New entries merged into the library.
    pub entries_added: Counter<u64>,
    /// Commands from the user, by `command`.
    pub commands: Counter<u64>,
}

impl Metrics {
    /// The process-wide instruments, created on first use. Install a meter
    /// provider before the first call for them to export anything.
    pub fn get() -> &'static Self {
        static METRICS: OnceLock<Metrics> = OnceLock::new();
        METRICS.get_or_init(|| {
            let meter = global::meter("buffer-engine");
            Metrics {
                fetches: meter
                    .u64_counter("buffer.fetches")
                    .with_description("Completed feed fetches by outcome")
                    .build(),
                entries_added: meter
                    .u64_counter("buffer.entries_added")
                    .with_description("New entries merged into the library")
                    .build(),
                commands: meter
                    .u64_counter("buffer.commands")
                    .with_description("User commands by kind")
                    .build(),
            }
        })
    }
}
