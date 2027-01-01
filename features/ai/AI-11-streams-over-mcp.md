---
id: AI-11
title: Streams over MCP
status: done
summary: An agent follows a stream or feeds a sink by path, through the gate with its policy and acts.
code:
  - crates/faces/sw_mcp/src/streams.rs
tests:
  - crates/faces/sw_mcp/tests/it/streams.rs
  - crates/faces/sw_mcp/tests/it/samples.rs
agents:
  inside: the tools follow and send, which the start text of the agent names
---

- `follow` takes a stream's items for up to 30 s or 1000 items. A counted or reliable stream,
  `session.history.changes` among them, answers each item at its position, its gaps and a cursor; `from` goes on from
  it.
- `follow` answers as soon as `limit` items came. `more` tells that items are left: the next one is there already, or
  the backlog of a resume is not at its end.
- `follow` opens only streams that only read. `send` writes up to 256 items into a sink; each item passes the gate.
- An item larger than a reply (`mcp.reply_max`) is never dropped in silence. A plain stream answers an error with both
  sizes. A counted one marks the item `unreadable` and goes on after it.
- A stream function that refuses its open answers its error under `opened`, with `means`.
- `capture.samples` comes whole over several calls: blocks of 1,024 samples, and `after` goes on from the `last` of one.
  Even samples carry a start and their exact rate as a fraction, such as 48000/1.
- Tests: `sw_mcp/tests/it/streams.rs`, against `sw_fake_device::FakeNumbers`.
