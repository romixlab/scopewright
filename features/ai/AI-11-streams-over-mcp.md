---
id: AI-11
title: Streams over MCP
status: done
summary: An agent follows a stream or feeds a sink by path, through the gate with its policy and acts.
code:
  - crates/faces/sw_mcp/src/streams.rs
tests:
  - crates/faces/sw_mcp/tests/it/streams.rs
---

- `follow` takes a stream's items for up to 30 s or 1000 items. A counted or reliable stream,
  `session.history.changes` among them, answers each item at its position, its gaps and a cursor; `from` goes on from
  it.
- `follow` opens only streams that only read. `send` writes up to 256 items into a sink; each item passes the gate.
- Tests: `sw_mcp/tests/it/streams.rs`, against `sw_fake_device::FakeNumbers`.
