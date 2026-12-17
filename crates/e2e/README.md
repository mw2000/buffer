# buffer-e2e

End-to-end checks of Buffer, run by the `e2e` binary: the real app stack
(the HTTP fetcher, ingest, the engine, the journal on real files, and the
GPUI reader window run headless) against fixture feeds served from
127.0.0.1. Nothing touches the internet.

`cargo run -p buffer-e2e` runs every scenario and exits non-zero if any
fails; `cargo run -p buffer-e2e -- <name>` runs the ones whose name
contains `<name>`.
