---
id: PLAT-33
title: Compared project moved
status: bug
summary: "`session.project.save_as` of a compared project moves its store, and the comparison keeps the old path until it is relinked."
code:
  - crates/commands/sw_commands/src/compare.rs
agents:
  inside: a fault of comparisons, told by PLAT-32
---

The comparison is relinked with `Store::relink`. Code: `sw_commands/src/compare.rs`.
