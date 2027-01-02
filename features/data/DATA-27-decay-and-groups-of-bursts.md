---
id: DATA-27
title: Decay and groups of bursts
status: wip
summary: Steps on a table that fit the decay of each burst of a curve and put bursts that are alike into groups.
code:
  - crates/domain/sw_steps/src/decay
  - crates/domain/sw_steps/src/groups.rs
  - crates/foundation/sw_burst_maths/src
tests:
  - crates/domain/sw_steps/tests/it/bursts.rs
  - crates/foundation/sw_burst_maths/tests/it
related: [DATA-16, DATA-20, TL-388]
agents:
  area: data
  can: "Fit the decay time and ring frequency of each burst of a curve, and group bursts that are alike."
  reach: [data.steps.list, data.steps.settings, data.steps.try_step, layouts.open_widget#data-step]
  lacks: A try takes the table with the call; for a table of the project run a recipe.
  words: [tau, exponential, ring-down, cluster, time constant]
---

- Done: "Decay of bursts" fits `a·exp(-t/tau)` to the envelope of each burst after its peak, and a second exponential where
  asked for and clearly there. Starts and ends come from a second table; without it the curve is one burst.
- Done: each burst is a row with its length, peak, energy, decay time and its error, ring frequency, quality of the fit and
  spacing. A burst that does not decay has no number there, and a column says why.
- Done: a burst without quiet samples before it is measured from the level it falls to, and the error of that level adds to
  the error of its decay time.
- Done: "Groups of bursts" compares chosen sizes, the shape in eight parts, or both. The table needs the column Length. The number of groups is set or proposed.
  Each burst gets its group and its distance to it; one that is too far from all, or lacks a value, is in none.
- Done: the group is a column of numbers, so a chart splits its curves and points by it. Group 1 is the largest.
- Done: the same table gives the same groups on every PC: the functions come from libm, and the order is fixed.
- Left: the spans of an events lane as the table of starts and ends. Its times are ticks of a clock, and a step takes numbers.
- Left: the noise under a ring that has no quiet samples before it. It is taken as 0, so much noise makes its time too long.
- Left: more than one channel of a curve at once.
