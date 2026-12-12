# Terminl

A customizable Windows terminal where CLI agents get real GUIs.

Terminl is a new terminal for Windows, built on ConPTY, xterm.js and Tauri. It aims to:

- **Go further than Windows Terminal on customization:** CSS themes, plugins, saved workspaces, modal keybindings, settings that reload while it runs, and an importer for your existing Windows Terminal settings.
- **Give CLI agents actual GUIs:** forms, diffs with accept/reject, tables, plan checklists and approval cards, rendered inline next to the agent's output or in a side panel.
- **Use open standards for agent UI:** [A2UI](https://a2ui.org/) for declarative components and [MCP Apps](https://modelcontextprotocol.io/seps/1865-mcp-apps-interactive-user-interfaces-for-mcp) for HTML UI. Agents such as Claude Code get a GUI through a built-in MCP server, with no code changes.
- **Treat agent UI as untrusted:** sandboxed, permission-gated, and always framed with where it came from.

> **Status:** planning. Nothing runs yet. See [PLAN.md](PLAN.md) for the full development plan and [docs/adr](docs/adr/) for design decisions.

## Roadmap

| Phase | Scope |
|-------|-------|
| 0 | Spikes: performance, inline anchoring, MCP round trip, MCP Apps proxy |
| 1 | Core terminal: tabs, panes, profiles, settings |
| 2 | Shell integration, command blocks, images |
| 3 | Agent GUI core: bridge, A2UI renderer, SDKs |
| 4 | MCP integration and MCP Apps proxy: **public alpha** |
| 5 | Plugins, CSS themes, workspaces |
| 6 | Accessibility, security review, packaging: **v1.0** |

Progress is tracked in [milestones](https://github.com/dave-aws/terminl/milestones) and [issues](https://github.com/dave-aws/terminl/issues).

## Contributing

The project is at the design stage. Feedback on the plan and the ADRs is welcome: open an issue.

## License

[MIT](LICENSE)
