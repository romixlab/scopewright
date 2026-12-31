---
id: PLAT-31
title: Page snapshots follow the wall clock
status: done
summary: The empty timeline's page snapshots drew the ruler at the system clock's time, so they changed with the time of day.
tests:
  - crates/product/scopewright/tests/it/pages.rs
agents:
  inside: a fault of a test
---

`pages.rs`'s `page_snapshots` and `the_empty_timeline_offers_the_ways_to_start` drew the empty timeline's ruler at the
system clock's time (`Session::new`), so its labels, and the snapshots, changed with the time of day.

- Done: fixed by 94634a4, which holds the session clock in the page snapshots (`tests/it/pages.rs`).
