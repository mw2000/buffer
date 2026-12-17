# xattr

A stand-in for `xattr` 0.2, which GPUI reaches through its HTTP client's
tar unpacker. Upstream 0.2.3 no longer builds against the `libc` the rest
of GPUI needs (it uses `libc::ENOATTR`, gone on Linux), and the unpacker
only ever calls `xattr::set`, so this crate provides that one function on
`rustix`. The root `Cargo.toml` wires it in with `[patch.crates-io]`.
