---
id: PLAT-86
title: Links that open a recording at a place
status: wip
summary: A text link names a project, a track, a time, the zoom, an item and a layout, and opens there later.
code:
  - crates/foundation/sw_address/src/lib.rs
  - crates/foundation/sw_address/src/read.rs
  - crates/foundation/sw_address/src/path.rs
tests:
  - crates/foundation/sw_address/tests/it/main.rs
  - fuzz/fuzz_targets/place.rs
---

`scopewright:place?v=1&project=…&name=…&track=I2C1&at=12.4..13.1&view=12..14` is a link to a place in a recording. The docs
of the crate `sw_address` list its keys. The links of an agent (`sw:12`, AI-28) end with the session; these stay.

- Only the project's id is required. Times count on the track's own clock, so they stay right when the project is opened on
  another day; without a track they are moments on UTC.
- What a version does not know or cannot read is told, and the rest is used.
