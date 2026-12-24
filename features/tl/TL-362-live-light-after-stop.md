---
id: TL-362
title: Live light goes out at Stop
status: bug
summary: A lane's light says "being recorded" after Stop until the project is saved; it goes out once the recording ends.
related: [TL-1]
code:
  - crates/domain/sw_session/src/tapes.rs
  - crates/ui/sw_timeline_ui/src/drawn.rs
---

The light reads which runs the store holds open. A run's writer stays open after Stop, until the project is saved or
closed, so the light stays on. `Tapes::grows` knows the difference and nothing asks it.

- Planned: the light follows whether the run may still get data, for each stream that stopped too.
- Planned: a test stops a recording and finds no lane that says "live: being recorded".
