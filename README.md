# Buffer

Buffer is a free and open-source feed reader for Linux, modelled on [NetNewsWire](https://netnewswire.com/) and written in Rust on [GPUI](https://www.gpui.rs).

It supports [RSS](https://cyber.harvard.edu/rss/rss.html), [Atom](https://datatracker.ietf.org/doc/html/rfc4287), and [JSON Feed](https://jsonfeed.org/), and imports and exports OPML. It keeps NetNewsWire's three panes and its single-key shortcuts. Your subscriptions and read state stay on your disk: no account, no sync.

![Buffer showing a feed, its timeline, and an article](assets/screenshot.png)

You can [report bugs and make feature requests](https://github.com/mw2000/buffer/issues) here on GitHub.

#### Building

Buffer needs Rust 1.90 or later and GPUI's system libraries. On Debian or Ubuntu:

```bash
sudo apt install build-essential clang cmake pkg-config libasound2-dev \
  libfontconfig-dev libfreetype-dev libwayland-dev libx11-xcb-dev \
  libxkbcommon-x11-dev libxkbcommon-dev libssl-dev libzstd-dev libvulkan-dev
```

Then build and run it:

```bash
git clone https://github.com/mw2000/buffer.git
cd buffer
cargo run --release --bin buffer
```

GPUI draws with Vulkan. Without a GPU, Mesa's `lavapipe` works under a Wayland compositor.

##### Nix

Try Buffer without installing it, or install it into your profile:

```bash
nix run github:mw2000/buffer
nix profile install github:mw2000/buffer
```

On NixOS, add `github:mw2000/buffer` as a flake input, then add `buffer.nixosModules.default` to your modules and set `programs.buffer.enable = true;`. `nix develop` opens a shell with the toolchain and system libraries for `cargo run`.

#### Testing

There are no unit tests. A deterministic simulator, an end-to-end suite, and a fuzzer are the test suite:

```bash
cargo run --release --bin sim -- --seeds 200
cargo run -p buffer-e2e
cargo run --release -p buffer-fuzz
```

#### License

MIT
