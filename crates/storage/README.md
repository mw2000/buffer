# buffer-storage

Crash-safe storage for the library: a write-ahead journal of CRC-checked,
length-prefixed records plus a checksummed snapshot, compacted at 16 MiB.
Recovery replays the journal past the snapshot and cuts off a torn tail; a
failed write heals by compacting on the next attempt. All of it runs over
the `Disk` port, which the app implements with files and the simulator with
an in-memory disk that tears writes and crashes.
