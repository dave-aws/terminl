# Terminl: Development Plan

A Windows terminal, built from scratch, that can be customized much more deeply than Windows Terminal and that lets CLI agents (Claude Code, Codex, Aider, custom scripts) draw real GUI elements (forms, buttons, diffs, tables, charts, approval cards) next to their text output.

> Status: planning. Plan revision 2 (2026-12-12). Decisions are recorded as ADRs in [`docs/adr/`](docs/adr/).

---

## 1. Goals, non-goals, success metrics

**Goals**
1. Match Windows Terminal on everything people use every day: tabs, split panes, profiles (PowerShell, cmd, WSL, Git Bash, SSH), true color, ligatures, Unicode and emoji, IME, search, and copy/paste.
2. Customize far more than Windows Terminal allows: themes written in CSS, a plugin API, custom keybinding actions, saved layouts, and settings that reload while the terminal runs.
3. Give agents a GUI, built on **existing open standards** rather than a new protocol: A2UI for declarative components and MCP Apps for HTML UI (see section 4).
4. Let existing agents use the GUI with no code changes, through a built-in MCP server.
5. Treat UI from agents as untrusted. An agent must not be able to read the clipboard or files, reach the network, or fake terminal chrome or permission prompts.

**Non-goals (v1)**
- macOS and Linux. Keep the core portable, but ship and test on Windows 10 22H2+ and Windows 11 only.
- Replacing the shell, or forking microsoft/terminal (ADR-0001).
- Inventing a new UI component format (ADR-0003).

**Success metrics for v1.0**
| Metric | Target |
|--------|--------|
| Output throughput (`cat` of a 100 MB file) | within 2× of Windows Terminal |
| Keypress-to-screen latency | p95 under 10 ms |
| Cold start to prompt | under 400 ms |
| Memory with 10 idle panes | under 300 MB |
| VT conformance | passes the `vttest` sections that Windows Terminal passes |
| Agent GUI with no code changes | Claude Code can show a form, a diff and a picker and receive the answer |

---

## 2. Prior art, and what Terminl does differently

| Project | What it does | What Terminl takes from it / does differently |
|---------|--------------|-----------------------------------------------|
| Windows Terminal | Native C++/XAML terminal using ConPTY | Same PTY layer; settings importer. Terminl adds web-based UI surfaces and plugins. |
| Wave Terminal | Open-source Electron terminal with web widgets | Shows that web widgets next to a terminal work. Terminl uses Tauri (lighter) and is agent-first with standard protocols. |
| Warp | Command blocks, AI built in | Takes command blocks (through OSC 133). Terminl is open, does not ship its own AI, and hosts any agent. |
| iTerm2 / kitty | Inline images, shell integration | Supports their image protocols through the xterm.js image addon. |
| VS Code terminal | xterm.js + shell integration | Same renderer and the same proven decoration approach. |
| MCP Apps hosts (Claude, ChatGPT, VS Code, Goose) | Render `ui://` HTML resources from MCP servers | Terminl becomes the first **terminal** MCP Apps host. |

---

## 3. Key decisions

| # | Decision | Choice | ADR |
|---|----------|--------|-----|
| D1 | Fork Windows Terminal or start fresh | **Start fresh** on ConPTY | [0001](docs/adr/0001-start-fresh-not-fork.md) |
| D2 | App shell, renderer, PTY | **Tauri 2** + **xterm.js 6** (WebGL) + **portable-pty** (ConPTY) | [0002](docs/adr/0002-tauri-xtermjs-conpty.md) |
| D3 | Declarative agent UI format | **A2UI v1.0**, with a Terminl component catalog | [0003](docs/adr/0003-adopt-a2ui-and-mcp-apps.md) |
| D4 | HTML agent UI | **MCP Apps** (`ui://` resources, `text/html;profile=mcp-app`) in a sandboxed iframe | [0003](docs/adr/0003-adopt-a2ui-and-mcp-apps.md) |
| D5 | Transport from a process to the terminal | Per-pane named pipe (JSON-RPC 2.0) + MCP shim; OSC only for discovery and simple one-shot renders | [0004](docs/adr/0004-transports.md) |
| D6 | Config format | **JSONC** + published JSON Schema + Windows Terminal `settings.json` importer | — |
| D7 | Languages | Rust (backend, bridge), TypeScript (frontend, SDK), Python (SDK) | — |

**Fallback for D2:** if spike S1 shows xterm.js cannot keep up with output throughput, switch to a native Rust core (`alacritty_terminal` + `wgpu`) and keep WebView2 only for agent UI overlays. Do not make this switch until a measurement shows it is needed.

**Why standards (D3/D4):** a component library written for one terminal locks agent authors into one host. A2UI is a transport-agnostic, declarative JSON format: renderers only render components from an approved catalog, so the format is data, not code. MCP Apps is the official MCP extension for HTML UI, which Claude, ChatGPT, VS Code and Goose already host. By adopting both, an agent written for Terminl also works in those hosts, and existing MCP servers that ship apps work in Terminl. Terminl's own work becomes the renderer, the host bridge and the terminal integration, which is where it adds value.

---

## 4. Agent GUI architecture

### 4.1 Overview
```
┌──────────────────────── Terminl.exe (Tauri) ─────────────────────────┐
│  Frontend (WebView2, TypeScript)                                      │
│  ┌──────────┐ ┌──────────────┐ ┌──────────────────────────────────┐  │
│  │ Tabs /   │ │ xterm.js per │ │ Surface host                      │  │
│  │ panes /  │ │ pane + addons│ │  - A2UI renderer (Terminl catalog)│  │
│  │ palette  │ │              │ │  - MCP Apps iframe sandbox        │  │
│  └──────────┘ └──────▲───────┘ │  - placement: inline/panel/overlay│  │
│                      │         └───────────────▲──────────────────┘  │
├──────────────────────┼─────────────────────────┼─────────────────────┤
│  Backend (Rust)      │ bytes                   │ surfaces / events   │
│  ┌───────────────┐ ┌─┴─────────────┐ ┌─────────┴──────────────────┐  │
│  │ Session mgr,  │ │ PTY (ConPTY)  │ │ Bridge                     │  │
│  │ config, hot-  │ │ per pane      │ │  - pane pipe (JSON-RPC)    │  │
│  │ reload        │ │               │ │  - MCP server + MCP proxy  │  │
│  └───────────────┘ └───────▲───────┘ │  - permissions, audit log  │  │
│                            │         └─────────────▲──────────────┘  │
└────────────────────────────┼───────────────────────┼─────────────────┘
                             │ stdin/stdout          │ JSON-RPC / MCP
                      ┌──────┴───────────────────────┴─────┐
                      │ Shell / CLI agent process          │
                      │ env: TERMINL_PIPE, TERMINL_PANE_ID │
                      └────────────────────────────────────┘
```

### 4.2 Three ways an agent gets a GUI (in order of priority)

**A. Built-in MCP server: no agent changes (primary path)**
Every pane exposes the `terminl` MCP server through a small `terminl-mcp.exe` stdio shim that connects to `TERMINL_PIPE`. `terminl mcp install` writes the entry into the agent's config (for example `.mcp.json` for Claude Code). Tools:
- `show_ui(a2ui, placement)`, `update_ui(surface_id, a2ui_messages)`, `close_ui(surface_id)`
- `ask_user(a2ui)`: blocks until the user submits and returns the values to the model
- Convenience tools built on A2UI: `show_diff`, `confirm`, `pick`, `show_table`, `show_plan`

The quality of the tool descriptions decides whether models use these tools, so they get their own work item and evaluation (Phase 4).

**B. MCP Apps proxy: third-party MCP servers with UI**
The agent (for example Claude Code) is the MCP client, and it cannot render HTML. `terminl mcp wrap -- <server command>` starts a proxy between the agent and any MCP server:
- Tool calls and results pass through unchanged, so the agent sees the same server.
- When a tool declares a `ui://` resource, the proxy fetches it (`resources/read`, MIME type `text/html;profile=mcp-app`) and Terminl renders it in the pane where the agent runs.
- The proxy implements the host side of the MCP Apps bridge (the app's `postMessage` calls back to its server), subject to the permissions in section 5.
This makes Terminl the first terminal MCP Apps host. Feasibility is confirmed in spike S4.

**C. SDK / pipe: agents built for Terminl**
`@terminl/agent` (TypeScript) and `terminl` (Python) talk JSON-RPC over `TERMINL_PIPE`, send A2UI messages, and receive events. Outside Terminl they fall back to plain text (or to another A2UI renderer), so agents stay usable in any terminal.

### 4.3 Discovery and capability negotiation
- Environment: `TERM_PROGRAM=Terminl`, `TERMINL_PIPE=\\.\pipe\terminl-<pane>-<token>`, `TERMINL_PANE_ID`.
- Handshake on the pipe: `terminl.hello {protocolVersion, a2uiVersions, catalog, placements, permissions}`, the same idea as A2UI capability negotiation. Use semantic versioning; never break the protocol without bumping the major version.
- Over SSH (where the environment variables are missing): an `OSC` query returns capabilities. Remote UI stays off until the user allows it for that host. The OSC number gets chosen in ADR-0004 after checking the existing allocations.

### 4.4 Terminl A2UI catalog (v0)
Use standard A2UI components wherever they exist. Add terminal-specific components under a `terminl.` namespace:
- `terminl.diff`: unified or side-by-side, with per-hunk accept/reject
- `terminl.approval`: an approve/deny card for tool calls, with "always allow"
- `terminl.plan`: a checklist with live status
- `terminl.log`: a streaming log view
- `terminl.filePicker`: the terminal opens a native dialog and returns only the path the user chose
- `terminl.code`: syntax-highlighted code with copy and "open in editor"

### 4.5 Placement
- **inline:** anchored to the current output line with xterm.js `registerMarker` + `registerDecoration`. Hidden while an alt-screen app runs, and moved to the panel if its anchor line is cleared.
- **panel:** side or bottom dock for each pane. Multiple surfaces appear as tabs.
- **overlay:** a modal over the pane (never over the whole window), for `ask_user`.
- After the agent exits, surfaces freeze into static snapshots in scrollback, and inputs become read-only.

---

## 5. Security model (required before any public release)

Agent UI is **untrusted input**. Threats: spoofing terminal or OS dialogs, phishing for credentials, exfiltrating data through the network, clipboard theft, UI that floods the terminal, a malicious MCP server sending HTML, and an SSH host the user does not control pushing UI.

1. **Provenance frame.** Every surface gets a frame that the terminal draws and the agent cannot style. It shows the source (pane, process, MCP server name) and a "remote" badge for content that arrives over SSH.
2. **Reserved chrome.** Agents cannot render the terminal's own permission dialogs, title bar or settings. Agent surfaces can never cover the tab bar or another pane.
3. **A2UI renders only catalog components.** Unknown component types are rejected, not passed through.
4. **MCP Apps sandbox.** iframe with `sandbox="allow-scripts"` (no same-origin), a strict CSP derived from the resource's declared metadata, no network by default, and no access to the clipboard, storage or top-level navigation. It talks to the host only through the MCP Apps `postMessage` bridge, and each method on that bridge is permission-gated.
5. **Capability permissions** for each profile, MCP server and SSH host: `ui.inline`, `ui.overlay`, `html`, `network`, `notify`, `filePicker`, `callServerTools`. The first use prompts the user, and the choice is remembered in settings.
6. **Bridge validation:** JSON Schema checks on every message, payload size caps (default 1 MB), rate limits, and a cap on the number of open surfaces.
7. **Pipe security.** Named pipe ACL restricted to the current user. Each pane gets a random token, passed through the environment and required in the handshake.
8. **Audit log.** Each agent UI event and user response is logged locally and can be viewed in a panel.
9. **Before release:** threat-model review, `cargo fuzz` on the bridge and OSC parsers, sandbox escape tests, and an external review.

---

## 6. Customization features

- **Settings:** JSONC with a schema, a GUI editor, hot reload, settings for each profile and each project (`.terminl.jsonc` in the repo root, opt-in and trust-gated like VS Code workspace trust).
- **Themes:** color schemes compatible with Windows Terminal and iTerm, plus **CSS themes** for the chrome. Background images, acrylic/mica, and per-pane opacity. A2UI surfaces use the same CSS variables, so agent UI matches the theme.
- **Keybindings:** every action bindable, chords, modal (vim-style) bindings, and bindings that run commands or plugin actions.
- **Workspaces:** saved tab, pane and command arrangements, restored on launch or opened with `terminl open <workspace>`.
- **Plugins:** TypeScript modules loaded in an isolated context with an API for commands, status-bar items, context-menu entries, output decorators (link detectors, highlighters) and custom A2UI catalog components. WASM plugins come after v1.
- **Shell integration:** OSC 133 (prompt marks gives command blocks, jump to prompt, exit status for each command), OSC 7 (cwd), OSC 8 (hyperlinks), OSC 9;4 (progress), OSC 52 (clipboard, permission-gated).
- **Extras:** quake/dropdown mode, a command palette, broadcast input to multiple panes, and a scrollback search with regex.

---

## 7. Repository layout
```
/app                 Tauri app (Rust: src-tauri/, TS: src/)
/crates/pty          ConPTY wrapper, process tree, resize
/crates/bridge       pane pipe server, MCP server, MCP Apps proxy, permissions
/crates/config       schema, loader, WT importer, hot-reload watcher
/packages/renderer   A2UI renderer + Terminl catalog + MCP Apps iframe host
/packages/sdk-ts     agent SDK (Node/Bun/Deno)
/sdk-python          agent SDK (Python)
/spec                Terminl bridge protocol + catalog (markdown + JSON Schema)
/docs/adr            architecture decision records
/examples            demo agents
```

---

## 8. Phased roadmap

Estimates assume one experienced developer working full time. Each phase is a GitHub milestone, and each bullet becomes an issue.

### Phase 0: Spikes (2 weeks)
- **S1 Performance:** Tauri + xterm.js (WebGL) + portable-pty. Measure the section 1 metrics against Windows Terminal. Go/no-go for ADR-0002.
- **S2 Inline anchoring:** render a component with `registerDecoration`. Check that it stays anchored while scrolling, resizing, reflowing, running `clear`, and entering the alt screen.
- **S3 MCP round trip:** a stub MCP server that Claude Code calls, which shows an A2UI form in a window and returns its values.
- **S4 MCP Apps proxy:** wrap an existing MCP Apps example server, pass tool calls through, and render its `ui://` resource.
- Deliverable: ADRs 0002–0004 marked Accepted or revised, with numbers.

### Phase 1: Core terminal MVP (5–7 weeks)
- ConPTY sessions, profile auto-detection (pwsh, Windows PowerShell, cmd, WSL distros, Git Bash), elevated profiles in a separate window.
- Tabs, split panes, drag to reorder, focus and zoom a pane, command palette.
- Fonts (ligatures, fallback), true color, cursor styles, selection, copy/paste with a warning for multi-line paste, URL detection, search.
- JSONC settings + schema + hot reload, Windows Terminal `settings.json` importer.
- CI on `windows-latest`: `cargo fmt/clippy/test`, `pnpm lint/test`, an app build, and performance benchmarks.
- **Exit:** you use it as your main terminal for one week. vim, htop in WSL, tmux, Claude Code and `git log` all behave.

### Phase 2: Shell integration and blocks (3 weeks)
- OSC 133/7/8/9;4/52, injection scripts for pwsh/bash/zsh/fish.
- Command blocks: collapse, copy output, rerun, exit status gutter.
- Images: sixel and the iTerm/kitty image protocols through the xterm.js image addon.

### Phase 3: Agent GUI core (5–6 weeks)
- Bridge crate: pane pipe, handshake, validation, permissions, audit log.
- Surface host: inline, panel and overlay placements; keyboard focus moving between the terminal and the UI; theming.
- A2UI renderer + Terminl catalog v0 (section 4.4).
- TS + Python SDKs with text fallback.
- Demo agents: a deploy wizard form, a streaming test-results table, and a diff review with per-hunk accept/reject.
- **Exit:** the demos work end to end; security items 1–3 and 5–8 in section 5 are done; fuzzing runs in CI.

### Phase 4: MCP integration (4–5 weeks)
- `terminl-mcp` shim, `terminl mcp install`, and the tools from section 4.2 A.
- Tool description evaluation: a set of scenarios measuring how often Claude Code picks the GUI tool when it helps and avoids it when it does not.
- MCP Apps proxy (section 4.2 B) + iframe sandbox (security item 4).
- Integration guides for Claude Code and at least one other MCP client.
- **Exit:** with no code changes, Claude Code shows a form, a diff and a picker in Terminl and gets the answer back. An existing MCP Apps server renders through the proxy.
- **This is the public alpha (about 4.5 months in).**

### Phase 5: Extensibility (4–6 weeks)
- Plugin API + loader + isolation, CSS theme engine, workspaces, plugin-registered catalog components, settings GUI editor.

### Phase 6: Hardening and release (4 weeks)
- Accessibility: xterm.js screen-reader mode, UIA exposure for agent surfaces, keyboard-only operation, high-contrast themes.
- Performance pass, opt-in crash reporting, auto-update, MSIX + winget packaging, code signing.
- External security review of the bridge, proxy and sandbox.
- **v1.0 release (about 7–8 months in).**

---

## 9. Testing strategy
- **VT correctness:** `vttest`/`esctest` runs, plus snapshot tests of buffer state for tricky sequences.
- **Protocol:** JSON Schema conformance, A2UI conformance against the upstream examples, golden render snapshots for each catalog component, and fuzzers on the bridge and OSC parsers.
- **UI:** Playwright through Tauri's WebDriver support, for tab, pane and surface flows.
- **Agent:** the tool-choice evaluation from Phase 4, rerun whenever a tool description changes.
- **Performance:** benchmarks in CI that fail on a regression above 10%.
- **Security:** sandbox escape tests (clipboard, network, `top.location`, storage) and spoofing tests.

## 10. Risks
| Risk | Impact | Mitigation |
|------|--------|-----------|
| xterm.js throughput or latency below Windows Terminal | High | Spike S1 first; native fallback (D2). |
| A2UI or MCP Apps specs change | Medium | Pin versions, negotiate them in the handshake, isolate them behind the renderer package. |
| The MCP Apps proxy hits limits of the agent's MCP client (timeouts, tool lists) | Medium | Spike S4; if needed, fall back to path A only. |
| Inline UI breaks on reflow, `clear` or alt-screen apps | Medium | Spike S2; move to the panel when the anchor is lost. |
| Models do not use the GUI tools | Medium | Tool-choice evaluation; tuned descriptions; text fallback. |
| UI spoofing or phishing | High | Section 5; nothing ships without the provenance frame and permissions. |
| ConPTY quirks | Medium | Target Windows 10 22H2+ / 11; a regression suite of quirk cases. |
| Scope creep | Medium | Plugin API waits until Phase 5; strict exit criteria per phase. |

## 11. Open questions
1. Upstream the Terminl catalog components (diff, approval, plan) to A2UI as proposals?
2. Should the MCP proxy also expose a pane's surfaces to agents in other panes?
3. Should the SDKs render a TUI fallback (`ink`/`textual`) instead of plain text?

## 12. References
- A2UI specification: https://a2ui.org/specification/v1.0-a2ui/
- MCP Apps (SEP-1865): https://modelcontextprotocol.io/seps/1865-mcp-apps-interactive-user-interfaces-for-mcp
- MCP Apps announcement: https://blog.modelcontextprotocol.io/posts/2026-01-26-mcp-apps/
- xterm.js API: https://github.com/xtermjs/xterm.js/blob/master/typings/xterm.d.ts
- ConPTY: https://learn.microsoft.com/windows/console/creating-a-pseudoconsole-session
