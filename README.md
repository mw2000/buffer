# Buffer

A clean, minimal native RSS reader built with Rust and Tauri.

## Stack

- **Backend** — Rust, [Tauri v2](https://v2.tauri.app), SQLite ([rusqlite](https://docs.rs/rusqlite)), [feed-rs](https://docs.rs/feed-rs), [ammonia](https://docs.rs/ammonia)
- **Frontend** — SvelteKit, Svelte 5, TypeScript
- **Storage** — Local SQLite database, no cloud sync

## Features

- Add and manage RSS/Atom feeds
- Three-panel layout: sidebar, article list, reading pane
- Unread counts and read/unread toggling
- HTML content rendering with sanitization
- Dark and light mode (follows system preference)
- Open articles in default browser

## Getting Started

### Prerequisites

- [Rust](https://rustup.rs) (stable)
- [Node.js](https://nodejs.org) (v18+)
- macOS, Linux, or Windows

### Development

```sh
npm install
npm run tauri dev
```

### Build

```sh
npm run tauri build
```

The app bundle will be at `src-tauri/target/release/bundle/`.

## License

MIT
