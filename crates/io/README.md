# buffer-io

The real adapters behind the core's ports, and the only crate besides the
window that touches the system: the wall clock, which never goes backwards;
the HTTP fetcher, whose worker threads fetch and ingest feeds; the image
client GPUI loads favicons and pictures through; library files written with
`fsync` and atomic rename, and the persistence thread that journals ops;
and the logging and OpenTelemetry setup.
