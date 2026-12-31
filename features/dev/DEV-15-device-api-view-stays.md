---
id: DEV-15
title: Device API view stays in view
status: done
summary: "Device API view stays in view (bug, fixed): after calls, a sideways scroll and Unroll, the view showed blank space with nothing to click."
code:
  - crates/ui/sw_tree_ui/src/level.rs
tests:
  - crates/product/scopewright/tests/it/devices.rs
media:
  - crates/product/scopewright/tests/snapshots/device_api_unrolled.png
agents:
  inside: a fault that is fixed
---

- Cause: a row wider than the tile (a long signature, an answer after it) overflowed, so the frame's fallback
  scrolled the whole tree sideways, header included; the short rows, every folded trait after Unroll, lay left
  of the view. Rows and the header now wrap at the view's width (`sw_tree_ui/src/level.rs`, `header.rs`).
- Test: `scopewright/tests/it/devices.rs`, snapshot `device_api_unrolled.png`.
