---
id: PLAT-36
title: Comparison lanes flip
status: done
summary: The timeline drew compared projects' lanes in either order from run to run, so the `tabs_comparison` snapshot failed most runs.
tests:
  - crates/product/scopewright/tests/it/tabs.rs
agents:
  inside: a fault that is fixed
---

The timeline drew the compared projects' lanes in either order from run to run, so the `tabs_comparison` snapshot of
`scopewright/tests/it/tabs.rs` failed most runs (5 of 6 on next 6f636dd).

- Done: eventfull's `Apart` tie-broke lanes on the projects' random ids; eventfull 0.108.0 keeps attach order
  instead (eventfull TRK-21). Repinned Cargo.lock. Test:
  `comparing_the_same_two_projects_draws_their_lanes_in_the_same_order_every_time` in `tabs.rs`.
