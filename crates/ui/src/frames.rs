//! Frame timing: how long the window takes to build each frame, and how
//! long after launch the first frame was ready.
//!
//! A frame starts when the root view renders and ends when the last element
//! has painted, so the time covers render, layout, and paint: the work the UI
//! thread does per frame. Both values go to OpenTelemetry histograms (no-ops
//! unless `BUFFER_OTEL=stdout`) and to `buffer::frame` debug and trace
//! events, which `RUST_LOG=buffer::frame=trace` prints for benchmarking.

use std::time::Instant;

use gpui::{IntoElement, Styled, canvas};
use opentelemetry::KeyValue;
use opentelemetry::global;
use opentelemetry::metrics::Histogram;

/// Records frame times; one per window.
#[derive(Clone, Debug)]
pub struct Frames {
    /// When the process started; taken by the first frame.
    launched: Option<Instant>,
    frame_ms: Histogram<f64>,
    startup_ms: Histogram<f64>,
}

impl Frames {
    /// Starts timing; `launched` is when `main` began.
    #[must_use]
    pub fn new(launched: Instant) -> Self {
        let meter = global::meter("buffer-app");
        Self {
            launched: Some(launched),
            frame_ms: meter
                .f64_histogram("buffer.ui.frame")
                .with_unit("ms")
                .with_description("UI thread time per frame: render, layout, and paint")
                .build(),
            startup_ms: meter
                .f64_histogram("buffer.ui.startup")
                .with_unit("ms")
                .with_description("Time from launch until the first frame has painted")
                .build(),
        }
    }

    /// An invisible element that, painted last, closes the frame that began
    /// at `started`.
    pub fn end_of_frame(&mut self, started: Instant) -> impl IntoElement {
        let launched = self.launched.take();
        let frame_ms = self.frame_ms.clone();
        let startup_ms = self.startup_ms.clone();
        canvas(
            |_, _, _| {},
            move |_, (), _, _| {
                let ms = Self::millis(started);
                frame_ms.record(ms, &[] as &[KeyValue]);
                tracing::trace!(target: "buffer::frame", ms, "frame");
                if let Some(launched) = launched {
                    let ms = Self::millis(launched);
                    startup_ms.record(ms, &[]);
                    tracing::debug!(target: "buffer::frame", ms, "first frame");
                }
            },
        )
        .absolute()
        .size_0()
    }
}

impl Frames {
    fn millis(since: Instant) -> f64 {
        since.elapsed().as_secs_f64() * 1000.0
    }
}
