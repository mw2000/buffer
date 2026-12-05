# Buffer

A fast, keyboard-first RSS reader for the desktop, written in Rust on
[GPUI](https://www.gpui.rs) (the UI framework behind Zed).

- **Built for one reader's diet.** Hacker News, geohot's blog, and Sam
  Altman's blog are built in. Substack publications are one shortcut away (`ctrl-n`):
  type a name (`stratechery`), a URL, or a custom domain, or import an OPML
  file of your subscriptions.
- **Smooth.** Network, parsing, HTML conversion, and `fsync` all happen off
  the UI thread. The UI thread only merges finished data and renders
  virtualized lists.
- **Looks and works like NetNewsWire.** Three panes: Smart Feeds (Today,
  All Unread, Starred) and collapsible folders (Hacker News, Blogs,
  Substack) with favicons and unread counts; a timeline of NetNewsWire-style
  cells; and an article view with NetNewsWire's header, typography, and
  inline images. NetNewsWire's single-key shortcuts, light and dark themes.
- **A clean reading view.** Articles are converted once into a small
  structured model (headings, paragraphs, quotes, lists, code, links,
  images). No web view, no scripts, no trackers.
- **Local.** Sources, read/unread state, and stars live in a crash-safe
  journal on your disk. No account, no sync.

## Running it

```sh
cargo run --release            # the app (binary: buffer)
```

Linux needs the usual GPUI system libraries; on Debian/Ubuntu:

```sh
sudo apt install build-essential clang cmake pkg-config libasound2-dev \
  libfontconfig-dev libfreetype-dev libwayland-dev libx11-xcb-dev \
  libxkbcommon-x11-dev libxkbcommon-dev libssl-dev libzstd-dev libvulkan-dev
```

GPUI renders with Vulkan on Linux (Metal on macOS). Without a GPU,
Mesa's `lavapipe` works on a Wayland compositor.

| Variable          | Effect                                                                 |
|-------------------|------------------------------------------------------------------------|
| `BUFFER_DATA_DIR` | Where the library lives. Default: the platform data dir + `/buffer`.   |
| `BUFFER_THEME`    | `light` or `dark` overrides the system appearance.                     |
| `RUST_LOG`        | Log filter for stderr, e.g. `info` or `buffer=debug`. Default: `warn`. |
| `BUFFER_OTEL`     | `stdout` exports OpenTelemetry traces and metrics to stdout. Default: off. |

### Keys

NetNewsWire's shortcuts, with a few extras where they do not clash.

| Key                       | Action                                                  |
|---------------------------|---------------------------------------------------------|
| `space` / `shift-space`   | page the article down / up; at the end, next unread     |
| `n` or `+` / `-`          | next / previous unread (next unread moves on to the next feed) |
| `↓` `j` / `↑`             | next / previous article (marks it read)                 |
| `z` `]` `J` / `a` `[` `K` | next / previous row in the sidebar                      |
| `r` or `u`                | toggle read                                             |
| `s`                       | toggle star                                             |
| `k`                       | mark all read in the timeline                           |
| `o`                       | mark older (below the selection) read                   |
| `m`                       | mark unread and go to the next unread                   |
| `l`                       | mark all read and go to the next unread feed            |
| `b`, `enter`              | open in browser                                         |
| `c`                       | open the Hacker News discussion                         |
| `,` / `.`                 | collapse / expand the selected folder                   |
| `;` / `'`                 | collapse / expand all folders                           |
| `1` `2` `3`               | Today / All Unread / Starred                            |
| `ctrl-n`                  | add a feed (see below)                                  |
| `R`, `ctrl-r`             | refresh all                                             |
| `delete` twice            | unsubscribe from the selected feed                      |
| `ctrl-q`                  | quit                                                    |

### Adding sources

Press `a` and type any of:

| Input                                    | Becomes                                   |
|------------------------------------------|-------------------------------------------|
| `stratechery`, `@stratechery`            | Substack `stratechery.substack.com`       |
| `substack noahpinion.blog`               | Substack on a custom domain               |
| `astralcodexten.com`                     | a site: its feed is discovered from the page, and Substacks are recognised by their feed |
| `hn`, `hn best`                          | Hacker News front page / best             |
| `geohot`, `sama`                         | the built-in blogs                        |
| `https://example.com/feed.xml`           | any RSS, Atom, or JSON feed               |
| `~/Downloads/subscriptions.opml`         | imports every feed in the OPML file       |

Sources are grouped in the sidebar folders Hacker News, Blogs, and Substack.
Hacker News items show the linked site, points, and comment counts, and `c`
opens the discussion.

## Architecture

```text
crates/
  buffer-core/   deterministic core: no IO, no clock, no threads
  buffer-sim/    deterministic simulation testing (the `sim` binary)
  buffer-app/    GPUI app and the real adapters (the `buffer` binary)
vendor/xattr/    one-line patch of a GPUI transitive dependency (see below)
```

**The core decides; adapters do IO.** Everything that decides what the
reader does lives in `buffer-core`. Everything nondeterministic is a port
the caller injects:

| Concern    | Port               | App                          | Simulator                         |
|------------|--------------------|------------------------------|-----------------------------------|
| Time       | `time::Clock`      | system clock, never backwards | clock the simulator advances      |
| Network    | `engine::Fetcher`  | 4 HTTP worker threads (`ureq`) | synthetic web with latency and faults |
| Storage    | `disk::Disk`       | files with `fsync` + atomic rename | in-memory disk with torn writes and crashes |
| Randomness | `prng::Prng`       | seeded from the clock        | seeded from `--seed`              |

**State changes are ops.** The `Library` (sources, entries, read and star
state) changes only through `Library::apply(&Op)`, and ops are
deterministic. The `Engine` turns user commands and finished fetches into
ops, applies them, and hands them back. The app sends them to a persistence
thread, which appends them to the `Journal`. Because the live library and
the journal fold the same ops, the simulator can check that they never
diverge, and that recovery after any crash yields exactly a prefix of
history that includes every acknowledged op.

**Storage** is a write-ahead journal of CRC-checked, length-prefixed
records plus a checksummed snapshot, compacted at 16 MiB. Recovery replays
the journal past the snapshot and cuts off a torn tail. A failed write is
never patched up in place: the journal keeps the ops in memory and heals by
compacting on the next attempt.

**Fetching** is scheduled per source: 30 minutes for blogs, 10 for Hacker
News, exponential backoff with jitter on failure (30 s doubling up to an
hour), at most 4 fetches in flight. Workers fetch *and* parse, so the UI
thread receives finished entries. Only new or changed entries are merged
and journaled (by content hash). If a URL serves a web page, its
`<link rel="alternate">` feed is followed, resolved against the URL after
redirects.

**HTML** is converted once, at ingest, into `article::Article`: an
iterative DOM walk with an explicit, bounded stack. Elements nested deeper
than 48 levels still contribute text but no structure, scripts and media
have no representation, and only `http`, `https`, and `mailto` links
survive.

**The UI** (`buffer-app/src/reader.rs` for state and keys, `view.rs` for
rendering, `theme.rs` for NetNewsWire's palettes) uses `uniform_list` for
the timeline and a virtualized `list` for the article, so only visible rows
and paragraphs are laid out. Timeline titles and summaries are wrapped with
GPUI's text shaper and cut at real line breaks, so they end on a word with
an ellipsis instead of clipping.

**Images** (favicons from each site's `/favicon.ico`, and up to 32 images
per article) load through GPUI's `img()`, backed by `images.rs`: an
`HttpClient` that hands downloads to 2 worker threads over a bounded queue,
capped at 4 MiB per image. GPUI decodes off the UI thread; each article has
its own image cache, dropped when you move on. Icons are SVGs compiled into
the binary (`assets.rs`).

### TigerStyle

The code follows [TigerStyle](https://github.com/tigerbeetle/tigerbeetle/blob/main/docs/TIGER_STYLE.md):

- **Every bound is explicit**, in one file: `buffer-core/src/limits.rs`
  (sources, entries per source, feed bytes, items per feed, article blocks
  and text, HTML depth, fetches in flight, timeouts, retries, journal record
  and snapshot sizes, queue depths, input length). Inputs over a limit are
  truncated or rejected, never allowed to grow.
- **Assertions on invariants.** `Library::assert_invariants` checks unread
  counts, indexes, limits, and uniqueness; debug builds run it after every
  op, and the simulator after every step. Articles, spans, the scheduler,
  and the engine assert their own contracts.
- **No recursion**, simple control flow, small functions, and no `unsafe`
  (`unsafe_code = "deny"` workspace-wide).

### Observability

Spans and metrics use `tracing` and OpenTelemetry. The core only records;
with no exporter installed (the default, and always in the simulator)
recording is a no-op. With `BUFFER_OTEL=stdout`, batching exporters on
their own threads write spans (`fetch`, `journal.append`,
`journal.compact`, `engine.command`) and metrics (`buffer.fetches` by
outcome, `buffer.entries_added`, `buffer.journal.bytes`,
`buffer.journal.compactions`, `buffer.commands` by command) to stdout,
flushed on quit.

## Testing: deterministic simulation

There are no unit tests and no CI; the simulator is the test suite.

```sh
cargo run --release --bin sim                          # one random seed
cargo run --release --bin sim -- --seed 42             # reproduce a seed
cargo run --release --bin sim -- --seeds 200           # sweep seeds 0..200
cargo run --release --bin sim -- --seeds 50 --steps 3000 --jobs 2
```

A seed determines everything about a run: what the synthetic web serves
(RSS, Atom, JSON Feed, Substack, hnrss-style Hacker News, broken XML, 404s,
oversized bodies, pages that redirect and link to their feed, posts that are
edited, re-dated, duplicated, untitled, deeply nested, or huge), which
requests fail or time out, which disk writes tear, when the process
crashes, and what the user does (types good and bad input into the
add-source bar, imports OPML, toggles read and star, marks whole timelines
or the part below a selection read, removes sources, refreshes). Each line ends with a fingerprint of the final library; the same
seed always prints the same line. A failure prints the command that
reproduces it, and the exit status is non-zero.

After every step the simulator checks:

- the library's structural invariants and limits;
- the live library equals the journal's replica;
- views agree with counts (unread, starred, per source and folder) and are
  sorted; Today is exactly the last 24 hours of All; every entry is in
  exactly one folder;
- marking a timeline read marks exactly its unread entries, journaling
  nothing when nothing changes;
- requests in flight agree between engine and network, within the limit.

After every crash it checks that recovery lands between the last
acknowledged op and the last appended one, and equals exactly that prefix
of history. At the end, faults stop and every source must refresh
successfully (liveness).

## Lints

`cargo clippy --all-targets` is clean with `clippy::pedantic`,
`unwrap_used`, `missing_docs`, `unreachable_pub`, `print_stdout`, and
friends (see `[workspace.lints]` in `Cargo.toml`). Formatting is
`cargo fmt` with `rustfmt.toml`.

## The vendored `xattr`

GPUI 0.2.2's HTTP client depends on `xattr` 0.2.3, which refers to
`libc::ENOATTR`. `libc` 0.2.186 and later no longer define it on Linux,
and GPUI's other dependencies require those versions. `vendor/xattr` is
that crate with one change (`ENOATTR` is `ENODATA` on Linux, as it always
was), applied with `[patch.crates-io]`. Drop it once GPUI moves on.

## License

MIT
