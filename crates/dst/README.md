# buffer-dst

Deterministic simulation testing for Buffer, run by the `sim` binary.

```text
cargo run --release --bin sim                       # one random seed
cargo run --release --bin sim -- --seed 42          # reproduce a seed
cargo run --release --bin sim -- --seeds 200        # sweep seeds 0..200
cargo run --release --bin sim -- --seed 7 --seeds 50 --steps 5000 --jobs 2
```

A seed fully determines a run: what the synthetic web serves and when it
fails, which disk writes tear and when the process crashes, and what the
user does. The engine, library, journal, OPML, and ingest run unchanged on
a simulated clock, network, and disk, and every invariant is checked after
every step. Seeds run in parallel (`--jobs`, default: one per core); the
exit status is non-zero if any seed fails, and each failure prints the
command that reproduces it.
