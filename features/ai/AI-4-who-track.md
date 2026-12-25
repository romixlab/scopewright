---
id: AI-4
title: Who track
status: wip
summary: Every action on hardware, with its actor, on the timeline next to what followed.
code:
  - crates/domain/sw_session/src/tapes.rs
  - crates/domain/sw_commands/src/acting.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/held.rs
related: [AI-8]
---

A passive capture has none. Done: each device call that acts lands as an act with its actor, approver, authority and
outcome on the Who track of the tape, or of a bench tape outside a recording (`sw_session/src/tapes.rs`,
`sw_commands/src/acting.rs`); `actors.acts` reads them. The acts are spans in the store (AI-8). A send into a sink is
one act; its items pass the gate one by one (`sw_commands_tests/tests/it/held.rs`).
