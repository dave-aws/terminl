# ADR-0004: Transports between a process and the terminal

**Status:** Proposed

## Context
A process inside a pane needs to send UI to the terminal and receive events back. Options: in-band escape sequences (OSC), an out-of-band channel, or MCP.

## Decision
1. **Per-pane named pipe** (`TERMINL_PIPE`), JSON-RPC 2.0, with a per-pane token in the handshake and an ACL limited to the current user. Used by the SDKs and by the MCP shim.
2. **`terminl-mcp` stdio shim** that agents register as an MCP server; it forwards to the pane pipe.
3. **OSC** only for capability discovery and simple one-shot renders, mainly over SSH. Events are not injected into stdin unless the process opts in. The OSC number gets chosen after checking existing allocations (iTerm2, kitty, WezTerm, Windows Terminal).

## Consequences
- Interactive, large and streaming UI never goes through the PTY byte stream.
- Over SSH, rich interaction needs forwarding, which is out of scope for v1.

## Alternatives considered
- **OSC only:** works everywhere, but returning events through stdin confuses most CLIs, and large payloads slow the stream.
- **Local HTTP/WebSocket:** an option for later; a named pipe is simpler to secure on Windows.
