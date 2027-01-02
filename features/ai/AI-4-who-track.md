---
id: AI-4
title: Who track
status: wip
summary: Every action on hardware, with its actor, on the timeline next to what followed.
code:
  - crates/domain/sw_session/src/tapes.rs
  - crates/commands/sw_commands/src/acting.rs
  - crates/commands/sw_commands/src/slot_acts.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/held.rs
  - crates/tests/sw_commands_tests/tests/it/moved.rs
related: [AI-8]
agents:
  area: agents
  can: Read who acted on the hardware, when, with what rights and with what outcome.
  reach: [actors.acts]
  words: [audit, history of actions, blame]
---

A passive capture has none. Done: each device call that acts lands as an act with its actor, approver, authority and
outcome on the Who track of the tape, or of a bench tape outside a recording (`sw_session/src/tapes.rs`,
`sw_commands/src/acting.rs`); `actors.acts` reads them. The acts are spans in the store (AI-8). A send into a sink is
one act; its items pass the gate one by one (`sw_commands_tests/tests/it/held.rs`).

A call approved for one device does not run on another one that took its place, and leaves one act, refused, with the
role and the path of the device it was for. A device that hears of the call writes the act itself. Where the slot
refuses first, as for a device whose API has no hash, `sw_commands/src/slot_acts.rs` writes it
(`sw_commands_tests/tests/it/moved.rs`). A refused read leaves none.
