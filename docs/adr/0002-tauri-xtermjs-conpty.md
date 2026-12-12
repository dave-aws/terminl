# ADR-0002: Tauri 2 + xterm.js + portable-pty

**Status:** Proposed. Goes to Accepted or Revised after spike S1.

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
