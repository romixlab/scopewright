---
id: AI-12
title: MCP hosted
status: done
summary: A running Scopewright takes agents over MCP.
code:
  - crates/faces/sw_serve/src/host.rs
  - crates/faces/sw_serve/src/bridge.rs
tests:
  - crates/faces/sw_serve/tests/it
  - crates/product/scopewright/tests/it/agents_socket.rs
agents:
  area: agents
  can: Connect an agent to the running app over MCP.
  reach: [scopewright mcp]
  words: [Claude Code, Codex, Gemini, server]
---

`claude mcp add scopewright -- scopewright mcp` connects Claude Code.

- Each window listens on a socket of its own, `ww/scopewright/mcp_N.sock` in the user's runtime folder
  (`sw_serve/src/host.rs`). The setting `mcp.socket` turns it off; it is on by default.
- Only the same user gets in: a folder of mode 0700, a socket of mode 0600, the peer's user checked at each accept.
  On Windows it is a named pipe with that user as its one access entry.
- Each connection is an agent actor of its own, behind the gate with its policies and approvals.
- `scopewright mcp` carries stdio to a window's socket (`sw_serve/src/bridge.rs`). It holds no session, so it has
  no way around the gate.
- It ends with 0 only after an agent spoke and closed stdin. A stdin that ends before a byte, no window, and a lost
  connection are errors on stderr.
- On Windows over ssh it is started as `cmd /c scopewright mcp`: PowerShell may not wait for a GUI program, nor hand
  stdin on. Not yet tried on a Windows PC.
- Bounds: 32 sessions at once, 30 s to open one, 1 MiB a message.
- Tests: `sw_serve/tests/it`, `scopewright/tests/it/agents_socket.rs`.
