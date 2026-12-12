# ADR-0003: Adopt A2UI and MCP Apps for agent UI

**Status:** Proposed. Confirmed by spikes S3 and S4.

## Context
Plan revision 1 defined a custom JSON component format. Two open standards now cover this ground:
- **A2UI** (a2ui.org, v1.0): a transport-agnostic, declarative JSON format for agent-generated UI. Renderers only render components from an approved catalog, so the format is data, not code.
- **MCP Apps** (SEP-1865, stable 2026-01-26, extension `io.modelcontextprotocol/ui`): MCP servers declare `ui://` resources served as `text/html;profile=mcp-app`, rendered by the host in a sandboxed iframe. Claude, ChatGPT, VS Code and Goose host it.

## Decision
- Declarative agent UI uses **A2UI**. Terminl ships a catalog of standard components plus `terminl.*` extensions (diff, approval, plan, log, filePicker, code).
- HTML agent UI uses **MCP Apps**. Terminl acts as an MCP Apps host, including through an MCP proxy (`terminl mcp wrap`) for agents that are MCP clients but cannot render HTML.
- No Terminl-specific component format.

## Consequences
- Agents built for Terminl also render in other A2UI and MCP Apps hosts, and existing MCP Apps servers work in Terminl.
- Terminl must track two external specs: pin versions and negotiate them in the bridge handshake.
- Terminl-specific components may not render elsewhere; they should be proposed upstream when stable.

## Alternatives considered
- **Custom format (revision 1):** more control, but locks agent authors into one host.
- **HTML only:** flexible, but weaker security, and harder for models to generate reliably than declarative components.
