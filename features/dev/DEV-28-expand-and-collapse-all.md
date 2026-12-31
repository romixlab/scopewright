---
id: DEV-28
title: Expand and collapse all
status: done
summary: The header folds or unfolds the whole tree; a trait that holds traits does the same for itself and all below it.
code:
  - crates/ui/sw_tree_ui/src/folding.rs
tests:
  - crates/ui/sw_tree_ui/tests/it/folding.rs
agents:
  inside: how the tree of the device view folds
---

Each fold is kept by path, so traits not drawn yet fold too. The walk takes the array elements already read, asks the
device nothing, and stops at 1,024 traits (`sw_tree_ui/src/folding.rs`). Test: `sw_tree_ui/tests/it/folding.rs`.
