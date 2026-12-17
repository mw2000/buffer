# buffer-fuzz

Seeded mutation fuzzing of Buffer's untrusted-input paths on stable Rust,
run by the `fuzz` binary: feed bodies, OPML files, article HTML, typed and
discovered feed addresses, and damaged library files.

```text
cargo run --release -p buffer-fuzz                              # every target, 10 s each
cargo run --release -p buffer-fuzz -- --target feed --seconds 300
cargo run --release -p buffer-fuzz -- --seed 7 --iterations 100000
cargo run --release -p buffer-fuzz -- --target html --replay target/fuzz/html-7-123.bin
```

Each target mutates a corpus of valid inputs with a seeded generator,
keeping mutants that produce an outcome it has not seen. Targets run in
parallel. A panic, from a check or from the core's own assertions, stops
the target, saves the input, and prints the command that replays it.
