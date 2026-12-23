---
id: AI-31
title: Guide for agents
status: done
summary: An agent learns the app from a short start text, reads worked calls by topic with `guide`, and describes single commands.
code:
  - crates/contracts/sw_api/guide
  - crates/contracts/sw_api/src/guide.rs
  - crates/faces/sw_mcp/src/guide.rs
tests:
  - crates/faces/sw_mcp/tests/it/guide.rs
  - crates/product/scopewright/tests/it/guide.rs
---

- Three levels: the start text (`guide/start.md`, the server's instructions), `guide` with a topic, `describe`.
- The start text says what the app is, its words, how values are written, what waits for a person, what cannot be read,
  and has the calls of the commonest jobs. The jobs come last, so a client that cuts the text cuts those.
- Topics: `find`, `record`, `devices`, `analyses`, `views`, `streams`. Without a topic the tool lists them.
- A test runs every worked call against a device that sends, with a person who allows what asks. Another checks each
  command named in the prose, and one in the app that `views` names every kind of view.
- Limits a test holds: the start text 4,096 characters, start text and tool schemas together 9,000 bytes, a topic 4,000
  bytes.
- When TL-7 lets an agent read closed tapes, the texts' notes on that limit go.
