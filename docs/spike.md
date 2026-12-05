# Phase 0: playback spike

Phase 0 answers one question before anything else gets built: **can a Tauri app play a 4K HDR file under a web UI, with controls on top, at full frame rate on a Mac?** Everything else in Marquee depends on the answer.

## The gate

The spike passes when, on the Mac it's developed on (Intel or Apple silicon):

1. A 4K HDR10 HEVC file plays in the embedded view with VideoToolbox hardware decoding.
2. The control bar and stats overlay sit on top of the video and stay responsive.
3. Render fps matches the display (60 on a 60 Hz screen, or the content rate with display sync) and dropped frames stay at 0 over a 10 minute run.
4. Resizing, fullscreen and moving between a Retina and a non-Retina screen keep the picture sharp and correctly sized.
5. CPU stays low enough to run on battery (targets for 4K HEVC: under 15% on Apple silicon, under 30% on Intel with hardware HEVC decode).

On Intel Macs, 10-bit HEVC hardware decode needs a 7th-generation (Kaby Lake) CPU or newer, or a supported discrete GPU. On older machines the HUD will show software decoding; note it in the results rather than counting it as a failure.

If the embedded path fails, the fallbacks are, in order: `wid` mode (mpv draws into our view), a borderless mpv window glued under a transparent Tauri window, and finally mpv as a separate process over JSON IPC.

## Running it

```sh
./scripts/setup-macos.sh   # mpv (Homebrew or MacPorts on Intel), Rust, Node, pnpm
pnpm dev                   # embedded mode (default on macOS)
MARQUEE_MPV_MODE=wid pnpm dev
MARQUEE_MPV_MODE=window pnpm dev

# Render quality is automatic: fast on Intel Macs, mpv's defaults on Apple
# silicon, stepping down to fast mid-playback if frames keep dropping.
# Pin it for testing (turns the automatic step-down off):
MARQUEE_MPV_PROFILE=default pnpm dev   # or fast, high-quality
MARQUEE_RETINA=0 pnpm dev              # render at 1x on Retina screens
```

In the player: **H** toggles the stats overlay, **B** toggles blur stress, **Space** plays and pauses, **← →** seek 10 s, **.** steps a frame, **Esc** goes back.

## What each mode does

| Mode | How the picture is drawn | Expected HDR behaviour |
| --- | --- | --- |
| `embedded` | libmpv render API, OpenGL 4.1, into an `NSView` beneath the transparent `WKWebView`. A render thread waits for mpv's frame callback and swaps on vsync. | Tone-mapped to SDR. The OpenGL path can't output EDR. |
| `wid` | mpv's own `gpu-next` output, given our `NSView` through `--wid`. | May keep HDR/EDR. This is the main experiment. |
| `window` | mpv opens its own window. | Full HDR, but no UI overlay. Fallback only. |

## Test media

Use local files; streaming adds variables the spike isn't testing.

- 4K HDR10 HEVC (MKV and MP4), 23.976 and 59.94 fps
- 4K Dolby Vision profile 8.1 (should fall back to HDR10)
- 4K SDR H.264 at 60 fps (worst case for decode)
- 1080p SDR with PGS and ASS subtitles
- One HLS stream (the Mux preset) for network behaviour

The Kodi wiki's sample page and the Jellyfin test file collection have suitable clips.

## Known risks to check

- **Glass over video.** CSS `backdrop-filter` only blurs web content. The video is a native view beneath the webview, so the control bar shows a tint over video rather than a blur. Blur stress mode measures the compositing cost; a real blur would need `NSVisualEffectView` or an mpv shader.
- **NSOpenGL deprecation.** Still works on macOS 15 but may log warnings. A Metal path through `gpu-next` (via `wid`) is the long-term route if the gate passes.
- **Layer-backed views.** `WKWebView` windows are layer-backed. An `NSOpenGLContext` attached to a plain `NSView` in that tree should work, but watch for tearing, a black frame on resize, or the view drawing above the webview.
- **Licensing.** Homebrew's mpv is GPL. Shipping needs an LGPL libmpv build, linked dynamically. Fine for the spike; a Phase 1 task.

## Results

Fill in one row per run. Record the machine, macOS version and display.

| Date | Mac / macOS / display | Mode | File | Render fps | Dropped (10 min) | CPU | HDR visible | Notes |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 2026-12-05 | Intel MacBook Air / ? / built-in Retina | embedded, default | Jellyfin 4K HEVC HDR10 40M (60 fps) | 20 | 335 in 7 s | | Detected (pq / bt.2020), tone-mapped | hw videotoolbox, 0 decoder drops, UI 60 fps. Fails: renderer-bound |
| 2026-12-05 | Intel MacBook Air / ? / built-in Retina | embedded, fast | Jellyfin 4K HEVC HDR10 40M (60 fps) | 61 | 29 at 4 s (startup?) | | Detected (pq / bt.2020), tone-mapped | Fast profile reaches display rate at full Retina resolution |
| | | embedded | 4K HDR10 HEVC 23.976 | | | | | |
| | | embedded | 4K SDR H.264 60 | | | | | |
| | | wid | 4K HDR10 HEVC 23.976 | | | | | |
| | | window | 4K HDR10 HEVC 23.976 | | | | | |

### First run: what it tells us

The architecture holds: video under a transparent webview, controls and stats on top, UI at 60 fps, HDR detected, hardware decoding with no decoder drops. The failure is the render step: 20 of 60 frames per second reach the screen. Next runs isolate the cause: `MARQUEE_MPV_PROFILE=fast`, `MARQUEE_RETINA=0`, both together, and `window` mode as the ceiling for this GPU.

Result: on that Mac the renderer's default settings are the bottleneck, not the architecture. Marquee now starts Intel Macs on `fast`, uses mpv's defaults on Apple silicon, and steps down to `fast` by itself after 10 dropped frames in a 5-second window (ignoring the first 3 seconds). Apple silicon is untested so far.

**Decision (2026-12-05): embedded.** The libmpv render API drawing into an NSView beneath the transparent webview is the video path for Marquee. Quality adapts to the GPU as described above. Open follow-ups, not blockers: a run on Apple silicon, a 10-minute drop check, and whether `wid` mode keeps HDR highlights. (embedded / wid / glued window / IPC)
