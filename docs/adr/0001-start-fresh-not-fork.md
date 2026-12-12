# ADR-0001: Start fresh on ConPTY instead of forking Windows Terminal

**Status:** Accepted, 2026-12-12

## Context
Windows Terminal (microsoft/terminal) is MIT-licensed and mature. It is written in C++/WinRT with XAML; a full build needs a heavy Visual Studio setup, and iteration is slow. Terminl's main features, web-based agent UI surfaces and a plugin system, would mean hosting WebView2 inside XAML islands and keeping a large fork in sync with upstream.

## Decision
Build a new application. Reuse what Windows Terminal relies on underneath: ConPTY, the Windows pseudo-console API, which any application can call.

## Consequences
- Rendering, tabs, panes and settings all have to be built, which the roadmap budgets for in Phase 1.
- Iteration on UI is fast (web frontend).
- No upstream merge burden.

## Alternatives considered
- **Fork microsoft/terminal:** rejected for the build cost and the XAML + WebView2 integration cost described above.
- **Extend Windows Terminal through its extension points:** Windows Terminal has no plugin API that could host custom UI surfaces.
