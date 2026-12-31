---
id: AI-8
title: Who track on the timeline
status: wip
summary: The acts kept in the eventfull store as spans of the Who track, drawn on the timeline next to the tracks they touched.
code:
  - crates/domain/sw_session/src/who.rs
  - crates/domain/sw_session/src/describe.rs
tests:
  - crates/contracts/sw_items/tests/it
related: [AI-20]
agents:
  inside: how the acts that AI-4 tells are stored and drawn
---

- Done: each tape is a run of the session's store in memory (`sw_capture::Captures`).
- Done: an act is a `sw_items::act` span on its actor's track, labelled Who, the actor named in the store
  (`sw_session/src/who.rs`). `actors.acts` reads them back from the store.
- Done: the stored act is `sw_items::act::Act`, its own type on wire line `w1.1` with an API snapshot and an
  evolution test (`sw_items/tests/it`). The call API's `ActView` stays on `w0`; `who.rs` converts.
- Done: the timeline panel draws each act on its actor's lane, named by its command, coloured by its outcome
  (`sw_session/src/describe.rs`, AI-20). Its tooltip says who acted, on what authority, with which arguments and
  effects.
- Missing: each actor's lane beside the device tracks its acts touched.
