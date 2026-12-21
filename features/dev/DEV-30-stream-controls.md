---
id: DEV-30
title: Stream controls
status: done
summary: A watched stream shows its rate over the last 2 s and the items lost when the view fell behind; Pause holds the items shown while counting on, Clear forgets items and counts (`sw_tree/src/watch.rs`, `sw_tree_ui/src/stream.rs`).
code:
  - crates/domain/sw_tree/src/watch.rs
  - crates/ui/sw_tree_ui/src/stream.rs
tests:
  - crates/ui/sw_tree_ui/tests/it/requests.rs
---

A watched stream shows its rate over the last 2 s and the items lost when the view fell behind; Pause holds the items
shown while counting on, Clear forgets items and counts (`sw_tree/src/watch.rs`, `sw_tree_ui/src/stream.rs`). Tests:
`sw_tree_ui/tests/it/requests.rs`. Not yet: observing properties, sinks fed several items, keyed and batched streams in
full (task P2482#21dec-1335).
