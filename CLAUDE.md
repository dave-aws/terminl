# Terminl

A Windows terminal built from scratch (not a Windows Terminal fork), with deeper customisation and real GUIs for CLI agents. Repo: https://github.com/dave-aws/terminl (public, MIT).

- `PLAN.md` holds the roadmap (revision 2); `docs/adr/` holds the decisions (0001–0004).
- GitHub issues and milestones track the work. Issue #1 is spike S1 (core terminal).

## Status (2026-12-12)

Spike S1, the core terminal, works and CI passes. One window runs one shell (pwsh, then powershell, then cmd) through ConPTY. Input, colours, PSReadLine, CJK, wrapping and resize all work.

Still open:
- **S1 measurements:** end-to-end throughput against Windows Terminal, keypress latency, cold start, and memory with 10 panes.
- **WebView2 memory:** it grew from ~250 MB to ~700 MB under an output flood, then plateaued. Not yet investigated; the target is under 300 MB for 10 panes.
- **Other spikes:** S2 (inline decoration anchoring), S3 (MCP round trip), S4 (MCP Apps proxy), and choosing the OSC number.
- **Phase 1:** tabs and split panes, profile auto-detection, JSONC settings with schema and hot reload, a Windows Terminal importer, search, and copy/paste.
- **Known gaps:**
  - The crate tests may load `target/debug/conpty.dll` through cargo's PATH instead of one pinned ConPTY.

## Layout

| Path | What it is |
|------|------------|
| `crates/pty` (`terminl-pty`) | ConPTY sessions over portable-pty 0.9. A `Session` runs reader, writer and waiter threads. Tests are in `tests/session.rs`; the benchmark is `examples/throughput.rs`. |
| `app/src-tauri` | Tauri 2 host. `pty.rs` holds the session table, framed output channel, flow control and commands; `main.rs` wires them up. |
| `app/src` | Frontend: xterm.js 6 (WebGL, unicode11, fit). `pty.ts` wraps the IPC; `main.ts` sets up the terminal. |
| `scripts/fetch-conpty.ps1` | Downloads the pinned sideloaded ConPTY into the gitignored `vendor/conpty/`. |

## Build and test

Run cargo from **PowerShell**, not Git Bash, because Git Bash's `/usr/bin/link` shadows MSVC's `link.exe`. The VS 2022 Build Tools (VCTools and the Windows 11 SDK) are installed.

```powershell
$env:Path = "$env:USERPROFILE\.cargo\bin;" + $env:Path
./scripts/fetch-conpty.ps1                     # once; build.rs copies it next to the exe
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
cd app; npm ci; npm run tauri dev              # run the app
cargo run -p terminl-pty --example throughput --release -- 100 chunked
```

CI (`.github/workflows/ci.yml`, windows-latest) runs fmt, clippy and tests, plus typecheck and build for the frontend.

## Invariants: don't break these

- **Cursor query at startup:** ConPTY sends `ESC[6n` at startup, and the child blocks until it gets a reply. xterm.js replies on its own, so `onData` must be registered before spawn. Tests and benchmarks reply `\x1b[1;1R` themselves.
- **One framed channel:** output and exit share a single channel (tag 0 is output, tag 1 is exit followed by a u32 LE code). Tauri orders messages only within a channel, so splitting them lets exit overtake output.
- **Backpressure:** the frontend calls `pty_ack(bytes)` after `term.write` completes. The reader blocks once more than `HIGH_WATER` (4 MiB) is unacked.
- **Session lifetime:**
  - Sessions belong to a window label.
  - `pty_reset` runs on page load, and `WindowEvent::Destroyed` closes the window's sessions.
  - The table is capped at `MAX_SESSIONS` (64).
  - Never drop the master or writer while holding a lock; take them out first.
- **Child processes on kill match Windows Terminal:** closing the pseudo-console ends console children (tested). Processes with their own console or window (`code .`, GUI apps) survive by design, so don't add a kill-on-close Job Object.
- **`Session::kill` returns `()`:** portable-pty 0.9 inverts the TerminateProcess success check on Windows, so don't trust its result.
- **Input limits:** input goes through a bounded queue (256) with `MAX_WRITE` of 64 KiB. The frontend calls `toWellFormed()` and splits input at 16000 code units without breaking surrogate pairs.
- **Sideloaded ConPTY:** Microsoft.Windows.Console.ConPTY 1.25.261109001 (`conpty.dll` plus `OpenConsole.exe`) is about 8.5× faster than the inbox copy (52 vs 6.1 MiB/s). `main.rs` restricts DLL search to the app dir and System32. The fetch script checks the SHA-256 and the Microsoft Authenticode subject.

## Conventions

- **Formatting:**
  - Rust uses edition 2024; `rustfmt.toml` pins it so standalone `rustfmt` agrees with `cargo fmt`.
  - TS/JS uses Biome with 2-space indent and 120-column lines (`app/biome.json`).
  - A global commit hook reformats staged files; check `cargo fmt --check` still passes afterwards.
- **Commits:** `<type>: <description>`.
- **Agent UI standards:** A2UI v1.0 (declarative) and MCP Apps (`ui://`, `text/html;profile=mcp-app`). A planned `terminl mcp wrap` proxy will render MCP Apps for terminal agents (ADR-0003).
- **Testing the GUI:** don't drive it with SendKeys. Focus is unreliable and keystrokes land in other windows.
