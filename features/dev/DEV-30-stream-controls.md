---
id: DEV-30
title: Stream controls
status: done
summary: A watched stream shows its rate over the last 2 s and the items lost when the view fell behind.
code:
  - crates/domain/sw_tree/src/watch.rs
  - crates/ui/sw_tree_ui/src/stream.rs
tests:
  - crates/ui/sw_tree_ui/tests/it/requests.rs
agents:
  inside: how the device view shows a stream, told by DEV-5
---

A watched stream shows its rate over the last 2 s and the items lost when the view fell behind; Pause holds the items
shown while counting on, Clear forgets items and counts (`sw_tree/src/watch.rs`, `sw_tree_ui/src/stream.rs`). Tests:
`sw_tree_ui/tests/it/requests.rs`. Observed
properties: DEV-33. Not yet: sinks fed several items, keyed and batched streams in
full (task P2482#21dec-1335).
