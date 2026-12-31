---
id: TL-12
title: Comments on drawn shapes
status: done
summary: A comment on a shape drawn on the timeline keeps its outline (eventfull's drawings).
code:
  - crates/ui/sw_timeline_ui/src/comments.rs
  - crates/domain/sw_session/src/items/mod.rs
tests:
  - crates/ui/sw_timeline_ui/src/comments.rs
  - crates/tests/sw_commands_tests/tests/it/threads.rs
agents:
  inside: a drawn shape is one more target of a comment, which TL-11 tells
---

- `Target::Shape` of `session.threads.comment` carries the outline, a piece per lane with its time and values.
- A shape with too many points, or over a lane whose data is on no tape, is refused with the reason.
