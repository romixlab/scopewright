---
id: PLAT-16
title: Async spans
status: done
summary: Calls held for a person, device calls and MCP tool calls each run as a logweaver async span, and a cancelled call records as dropped.
code:
  - crates/commands/sw_commands/src/acting.rs
  - crates/faces/sw_mcp/src/server.rs
agents:
  inside: how the app's own log records calls
---

A call held for a person, a device call and an MCP tool call each run as a logweaver async span, held across its
`.await`; a call that is given up or cancelled drops its span and records as dropped. Code: `marks.rs`, `held.rs`,
`acting.rs` in `sw_commands`; `marks.rs`, `server.rs` in `sw_mcp`. Tests: `tests/it/marks.rs` in both.
