---
id: DEV-25
title: Effect badges
status: done
summary: Each item shows its effects (wire_weaver API-58) as badges, their meaning on hover, a property's as those of its write; an item without any, as older firmware serves, says `undeclared` (`sw_tree_ui/src/effects.rs`).
code:
  - crates/ui/sw_tree_ui/src/effects.rs
tests:
  - crates/tests/sw_fake_device/src/store.rs
  - crates/ui/sw_tree_ui/tests/it/effects.rs
---

Each item shows its effects (wire_weaver API-58) as badges, their meaning on hover, a property's as those of its write;
an item without any, as older firmware serves, says `undeclared` (`sw_tree_ui/src/effects.rs`). The fake's store has an
item per effect (`sw_fake_device/src/store.rs`). Test: `sw_tree_ui/tests/it/effects.rs`.
