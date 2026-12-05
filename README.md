<img src="docs/brand/app-icon-1024.png" width="128" alt="Marquee app icon">

# Marquee

A fast, beautiful desktop client for Stremio-compatible streaming addons. Marquee aims for the feel of Apple TV on the Mac: big artwork, instant navigation, and a player that gets out of the way.

> **Status:** early development. The playback spike (Phase 0, [docs/spike.md](docs/spike.md)) is waiting on Mac test results, and the Phase 1 core loop is in progress: addons, Home, details, source picking and resume.

## What it will do

- Works with the addons you already use, through the open Stremio addon protocol
- Skip intros and recaps automatically, with a countdown you can cancel
- Embedded subtitles first, then addon subtitles
- Full cast and crew, Letterboxd and Rotten Tomatoes ratings
- Playlists, a watch diary with dates and scores, and watch history
- Plays direct HTTP streams through mpv, including 4K HDR

Marquee doesn't host, index or provide any content. It is a player for sources you add.

## Architecture

```
apps/desktop          Tauri 2 shell and React 19 UI
  src-tauri/          Rust: window, commands, video surface setup
  src/                TypeScript: library and player screens
crates/addon-client   Stremio addon protocol: manifests, routing, catalogs, streams
crates/core           App core: SQLite storage, installed addons, results combined across addons
crates/mpv-host       libmpv wrapper and the macOS video surface under the webview
docs/                 Spike plan and results
```

Video is drawn by libmpv into a native view beneath a transparent webview, so the interface is ordinary web UI layered over native playback.

Anything an addon returns is treated as untrusted: responses are size-limited and parsed into strict types, private network addresses are refused, and the UI can only send the player an allowlisted set of commands.

## Development

Requires macOS 12+, Rust (stable), Node 22 with pnpm, and libmpv: from Homebrew on Apple silicon, or from MacPorts (`mpv +libmpv`) on Intel, where Homebrew no longer ships prebuilt packages. The setup script handles both.

```sh
./scripts/setup-macos.sh
pnpm dev
```

Tests:

```sh
cargo test --workspace --exclude marquee-desktop
pnpm typecheck
```

On Linux, install `libmpv-dev` and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/). The player runs in its own window there; embedded video is macOS only for now.

## License

[MIT](LICENSE) © 2026 Daniel Owusu Mensah
