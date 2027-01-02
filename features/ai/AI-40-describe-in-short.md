---
id: AI-40
title: Commands told in short
status: done
summary: Describe tells commands in short, several at once and each shared type once, the whole schema on request; an error says what it means.
tests:
  - crates/faces/sw_mcp/tests/it/catalogue.rs
  - crates/faces/sw_mcp/tests/it/calls.rs
  - crates/faces/sw_mcp/tests/it/samples.rs
agents:
  inside: how describe tells a command in short
---

- The short form is made from the JSON Schema (`sw_mcp/src/short.rs`): `{at: "1 s", name?: text up to 64}`. A quantity
  is an example with its unit.
- The short form says nothing of the errors. `full` names them: each with the first words of its docs, one that wraps
  another with the names of those.
- `tool` names the one that takes the command: `query`, `execute`, `follow` for a stream, `send` for a sink.
- A command that takes a bare `TrackId` or `RunId` takes the whole reference of `capture.tracks` too (`sw_mcp/src/refs.rs`).
- `full` gives the schema with every definition once (`sw_mcp/src/definitions.rs`); two devices' types of one name get
  a number.
- A whole answer over `mcp.reply_max` leaves out its largest types and names them in `left_out`; `types` with those
  names gives them.
- An answer with `Err` carries `means`: the docs of the error with its values filled in (`sw_mcp/src/calls.rs`).
- A test describes every command in both forms and holds the short one to a size.
