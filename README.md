# Buffer

A fast, keyboard-first RSS reader for the desktop, written in Rust on
[GPUI](https://www.gpui.rs) (the UI framework behind Zed).

- **Your subscriptions, nobody else's.** Buffer starts empty and offers
  two ways in: Add Feed (`ctrl-n`), which takes a feed or site address and
  finds the feed, or Import Subscriptions, which reads an OPML file from any
  other reader. Folders, names, and order are yours.
- **Smooth.** Network, parsing, HTML conversion, and `fsync` all happen off
  the UI thread. The UI thread only merges finished data and renders
  virtualized lists.
- **Looks and works like NetNewsWire.** Three panes: Smart Feeds (Today,
  All Unread, Starred), then your feeds and collapsible folders with
  favicons and unread counts; a timeline of NetNewsWire-style
  cells; and an article view with NetNewsWire's header, typography, and
  inline images. NetNewsWire's single-key shortcuts, context menus, sheets,
  drag-and-drop between folders, and light and dark themes. Where
  NetNewsWire has no such feature, neither does Buffer.
- **NetNewsWire 7's glass look.** A floating, translucent sidebar; one
  toolbar row across the window, its glass capsules floating over content
  that scrolls underneath; large
  corner radii, soft selection, few separators, and capsule-shaped buttons
  in sheets.
- **A clean reading view.** Articles are converted once into a small
  structured model (headings, paragraphs, quotes, lists, code, links,
  images). No web view, no scripts, no trackers.
- **Local.** Sources, read/unread state, and stars live in a crash-safe
  journal on your disk. No account, no sync.

## Installing on NixOS

Add the flake to your system flake and enable the module:

```nix
{
  inputs.buffer.url = "github:mw2000/buffer";

  outputs = { nixpkgs, buffer, ... }: {
    nixosConfigurations.my-machine = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux";
      modules = [
        ./configuration.nix
        buffer.nixosModules.default
        { programs.buffer.enable = true; }
      ];
    };
  };
}
```

Or try it without installing, or install it into your profile:

```sh
nix run github:mw2000/buffer
nix profile install github:mw2000/buffer
```

The package installs a desktop entry and icon, so Buffer shows up in app
launchers. `overlays.default` adds `pkgs.buffer` if you prefer an overlay.
For development, `nix develop` gives a shell with the toolchain and system
libraries, where `cargo run --release --bin buffer` works.

## Running it

```sh
cargo run --release --bin buffer   # the app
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
| `BUFFER_BLUR`     | `on` or `off` overrides whether the sidebar is translucent (see below). |
| `RUST_LOG`        | Log filter for stderr, e.g. `info` or `buffer=debug`. Default: `warn`. |
| `BUFFER_OTEL`     | `stdout` exports OpenTelemetry traces and metrics to stdout. Default: off. |

### Glass and compositor blur

The sidebar is glass: it shows the desktop behind the window, blurred,
where the compositor can blur. macOS always can. On Linux, Buffer asks the
Wayland compositor for KDE's `org_kde_kwin_blur_manager` at launch (KWin
has it) and also trusts Hyprland, which blurs every translucent window.
Everywhere else (GNOME, Sway, X11) nothing would blur the desktop, so the
window stays opaque and the sidebar is a frosted tint instead: unblurred
wallpaper behind text would be unreadable. Menus, sheets, and toolbar
capsules are always opaque, because nothing in a window can blur what is
under it. None of this samples pixels, so it costs no frame time.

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
| `ctrl-shift-n`            | new folder                                              |
| `delete`                  | delete the selected feed or folder (asks first)         |
| `ctrl-q`                  | quit                                                    |

### Managing feeds

**Add Feed** (`ctrl-n`, or the + button) asks for an address, an optional
name, and a folder (Tab moves between them; Return adds; Escape cancels).
It accepts:

| Input                                    | Becomes                                   |
|------------------------------------------|-------------------------------------------|
| `https://example.com/feed.xml`           | that RSS, Atom, or JSON feed              |
| `jvns.ca`                                | a site: its feed is found from the page   |
| `stratechery`, `@stratechery`            | Substack `stratechery.substack.com`       |
| `substack noahpinion.blog`               | a Substack on its own domain              |

The sheet stays open while it finds the feed, and says why if there is
none (“Can’t add a feed because no feed was found.”) or it is already
followed. Hacker News feeds (from hnrss.org or news.ycombinator.com) show
points, comment counts, and the linked site, and `c` opens the discussion.

Right-click a feed, folder, smart feed, or article for NetNewsWire's
context menu: Mark All as Read, Open Home Page, Copy Feed URL, Rename…,
Delete…; for articles Mark as Read/Starred, Mark Above/Below as Read, Open
in Browser, and so on. Drag a feed onto a folder to move it, or onto the
Feeds heading to move it to the top level. Deleting a feed or folder asks
first; deleting a folder deletes its feeds, as in NetNewsWire.

**Import and Export Subscriptions** are in the + menu and use the system
file picker (on Linux, the XDG desktop portal). Folders in the OPML file
become folders; nested folders are flattened into the outermost one.

## Architecture

```text
bin/
  buffer/   GPUI app and the real adapters (the `buffer` binary)
crates/
  core/     buffer-core: deterministic core, no IO, no clock, no threads
  dst/      buffer-dst: deterministic simulation testing (the `sim` binary)
  e2e/      buffer-e2e: the real app stack against a local server (the `e2e` binary)
  fuzz/     buffer-fuzz: seeded mutation fuzzing on stable Rust (the `fuzz` binary)
  xattr/    stand-in for a broken GPUI transitive dependency (see below)
```

`bin/buffer` is a library plus a thin `main`: `Services::start` recovers
the library and starts the fetch and persistence threads, `Reader::new`
builds the window on them, and the e2e suite drives the same `Reader`
headless.

**The core decides; adapters do IO.** Everything that decides what the
reader does lives in `crates/core`. Everything nondeterministic is a port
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
records plus a snapshot whose checksum covers its header and body,
compacted at 16 MiB. Recovery replays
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

**The UI** (`bin/buffer/src/reader.rs` for state and keys, `view.rs` for
rendering, `theme.rs` for NetNewsWire's palettes and radii, `glass.rs` for
the floating surfaces, `backdrop.rs` for blur detection) uses `uniform_list` for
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

- **Every bound is explicit**, in one file: `crates/core/src/limits.rs`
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
`buffer.journal.compactions`, `buffer.commands` by command, and the UI
thread's `buffer.ui.frame` and `buffer.ui.startup` times) to stdout,
flushed on quit. `RUST_LOG=buffer::frame=trace` prints every frame's time
(render, layout, and paint) and the time to the first frame, for
benchmarking a change.

## Testing

There are no unit tests and no CI. Three binaries are the test suite: the
simulator checks the core's logic under every fault a seed can produce,
the e2e suite checks the real adapters and window against real files and
sockets, and the fuzzer checks every parser of untrusted bytes.

```sh
cargo run --release --bin sim -- --seeds 200   # deterministic simulation
cargo run -p buffer-e2e                        # end to end, about a second
cargo run --release -p buffer-fuzz             # every fuzz target, 10 s each
```

Build the app with `--bin buffer` (or `-p buffer`), as above. The e2e
suite turns on GPUI's `test-support` feature, and Cargo unifies features
across everything one command builds, so `cargo build --workspace` builds
the app with GPUI's test hooks too.

### Deterministic simulation (`crates/dst`)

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
Add Feed sheet, imports nested OPML, exports and re-imports it, creates,
renames, and deletes folders, renames and moves feeds, toggles read and
star, marks whole timelines or the part below a selection read, removes
feeds, refreshes). Every run starts from an empty library, as a fresh
install does. Each line ends with a fingerprint of the final library; the same
seed always prints the same line. A failure prints the command that
reproduces it, and the exit status is non-zero.

After every step the simulator checks:

- the library's structural invariants and limits;
- the live library equals the journal's replica;
- views agree with counts (unread, starred, per source and folder) and are
  sorted; Today is exactly the last 24 hours of All; folders and the top
  level partition the entries; no feed is in a deleted folder; folder names
  are unique ignoring case; untitled posts are titled by their text;
- exported OPML reads back as the same feeds in the same folders, and
  importing it again changes nothing;
- marking a timeline read marks exactly its unread entries, journaling
  nothing when nothing changes;
- requests in flight agree between engine and network, within the limit.

After every crash it checks that recovery lands between the last
acknowledged op and the last appended one, and equals exactly that prefix
of history. At the end, faults stop and every source must refresh
successfully (liveness).

### End to end (`crates/e2e`)

```sh
cargo run -p buffer-e2e              # every scenario
cargo run -p buffer-e2e -- window    # scenarios whose name contains "window"
```

A fixture server on `127.0.0.1` serves RSS, Atom, and JSON feeds, a blog
page that links to its feed, an OPML file, and bad responses (garbage, a
404, a body over the size limit, a redirect loop). Nothing touches the
internet. The scenarios run the app's real `HttpFetcher`, ingest, engine,
and journal on files in a temp directory:

- **formats**: each feed format ingests with its title, entries, links, and
  untitled posts titled by their text;
- **refresh**: refetching unchanged feeds adds and unreads nothing;
- **discovery**: adding the blog page subscribes to the feed it links to;
- **failures**: each bad response leaves a reason and no entries;
- **opml**: an import makes the right folders and skips duplicates, and
  the export lists exactly the subscriptions;
- **recovery**: read and star state survive a restart, a compaction, and a
  journal cut mid-record, and a write after that recovery survives too;
- **window**: the GPUI `Reader`, headless on GPUI's test platform, adds a
  feed by typing `ctrl-n`, its URL, and `enter`, then reads and stars an
  entry with `j` and `s`; after quitting, the files on disk hold exactly
  what the window showed.

### Fuzzing (`crates/fuzz`)

```sh
cargo run --release -p buffer-fuzz -- --target feed --seconds 600
cargo run --release -p buffer-fuzz -- --seed 7 --iterations 100000
cargo run --release -p buffer-fuzz -- --target html --replay target/fuzz/html-7-123.bin
```

A stable-Rust, seeded mutation fuzzer: no nightly toolchain, no
`cargo-fuzz`. Each target starts from the e2e fixtures, mutates them
(bit flips, deletions, duplicated ranges, splices, and per-target tokens
such as `<item>` or `<link rel="alternate"`), and keeps mutants whose
outcome has a shape it has not seen. It is not coverage-guided, so it
explores less deeply than libFuzzer would. A panic stops the target, saves
the input under `target/fuzz/`, and prints the command that replays it.

| Target      | Input                     | Checks                                                            |
|-------------|---------------------------|-------------------------------------------------------------------|
| `feed`      | a feed body               | ingest as a plain and a Hacker News feed stays within every limit; merging it twice changes nothing the second time |
| `opml`      | an OPML file              | the import is bounded and duplicate-free; the export lists exactly the subscriptions |
| `html`      | an article body           | the article model is valid and bounded; the preview is one bounded line |
| `discovery` | a web page, or typed text | a discovered feed URL is absolute http(s) and bounded; so is any feed the Add Feed text becomes |
| `journal`   | damaged library files     | recovery either refuses the files or yields a state that existed, and a write after recovery survives the next one |

## Lints

`cargo clippy --all-targets` is clean with `clippy::pedantic`,
`unwrap_used`, `missing_docs`, `unreachable_pub`, `print_stdout`, and
friends (see `[workspace.lints]` in `Cargo.toml`). Formatting is
`cargo fmt` with `rustfmt.toml`.

## The `xattr` stand-in

GPUI 0.2.2's HTTP client depends on `xattr` 0.2.3, which refers to
`libc::ENOATTR`, gone from `libc` on Linux since 0.2.186. GPUI only calls
`xattr::set`, so `crates/xattr` provides that one function (on `rustix`,
already in the tree) and `[patch.crates-io]` swaps it in. Drop it once
GPUI moves on.

## License

MIT
