# ADR-0002: Tauri 2 + xterm.js + portable-pty

**Status:** Proposed. PTY-layer results are in (below); the end-to-end measurement through xterm.js is still open.

## Context
Terminl needs a fast terminal renderer and a frontend where rich agent UI is cheap to build.

## Decision
- **Tauri 2:** Rust backend, WebView2 frontend. Smaller and lighter than Electron.
- **xterm.js 6** with the WebGL renderer: proven in VS Code. Provides `parser.registerOscHandler` and markers plus decorations (`registerMarker`/`registerDecoration`) that anchor DOM elements to buffer lines, which inline agent UI needs.
- **portable-pty** (ConPTY) for sessions.

## Go/no-go (spike S1)
Throughput within 2x of Windows Terminal on a 100 MB `cat`; keypress-to-screen p95 under 10 ms; 10 idle panes under 300 MB.

## Fallback
Native Rust core (`alacritty_terminal` for VT parsing, `wgpu` for rendering), keeping WebView2 only for agent UI overlays. Adopt it only if S1 fails.

## Alternatives considered
- **Electron:** works (Wave, Hyper), but uses more memory and starts slower.
- **Fully native from the start:** best performance, but much more work for agent UI.

## Spike S1 results so far (2026-12-12)

Measured with `crates/pty/examples/throughput.rs` (PTY layer only, no rendering), 100 MiB of 82-byte lines, 120x40, Windows 11 23H2, release build.

| Producer | ConPTY | Time | Rate |
|----------|--------|------|------|
| 64 KiB writes | built into Windows | 16.4 s | 6.1 MiB/s |
| 64 KiB writes | Microsoft.Windows.Console.ConPTY 1.25.261109001 (sideloaded) | 1.9 s | **52 MiB/s** |
| `cmd /c type` | built into Windows | 76.0 s | 1.3 MiB/s |
| `cmd /c type` | sideloaded | 58.0 s | 1.7 MiB/s |

(`cmd /c type file > NUL` alone takes 1.9 s, so `type`'s small writes are what ConPTY handles slowly.)

Findings:
1. **Ship Microsoft's ConPTY next to the binary**, as Windows Terminal does: 8.5x faster. `scripts/fetch-conpty.ps1` downloads a pinned, SHA-256 and Authenticode-checked copy into `vendor/conpty`; `app/src-tauri/build.rs` copies it next to the executable, where portable-pty loads it in preference to the inbox copy.
2. ConPTY sends `ESC [ 6 n` at startup and blocks the child until the host answers. xterm.js answers automatically; non-terminal hosts (tests, benchmarks) must reply.
3. Windows Terminal uses the same OpenConsole host, so the PTY layer is at parity by construction. What remains to measure is Terminl's own overhead: IPC through a Tauri channel plus xterm.js parsing and WebGL rendering.

Remaining for S1: end-to-end time of the chunked producer inside Terminl vs Windows Terminal, input latency, startup time, and memory with 10 panes.
