---
id: DATA-16
title: Steps on curves
status: wip
summary: Spikes, baseline, smoothing, ripple, scale, range, spacing and a fit of bands as steps on a table.
code:
  - crates/domain/sw_steps/src
  - crates/domain/sw_data/src/steps
tests:
  - crates/domain/sw_steps/tests/it
related: [DATA-14, DATA-17]
---

A step takes a table and settings and gives new tables. The table that went in is never changed.

- Done: a step of any module runs on tables in memory, tells how far it is, and can be stopped (`steps::run`).
- Done: the baseline: arpls with its stiffness, and regions left out. It says whether it settled.
- Left: the other steps, each with units, ranges and a sentence on when it misleads.
