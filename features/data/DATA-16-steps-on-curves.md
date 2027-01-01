---
id: DATA-16
title: Steps on curves
status: wip
summary: Spikes, baseline, smoothing, ripple, scale, range, spacing and a fit of bands as steps on a table.
code:
  - crates/domain/sw_steps/src
  - crates/domain/sw_step_run/src
tests:
  - crates/domain/sw_steps/tests/it
related: [DATA-14, DATA-17, DATA-27]
agents:
  area: data
  can: "Treat a curve in steps: remove spikes and baseline, smooth, resample, normalise, find and fit bands."
  reach: [data.steps.list, data.steps.settings, data.steps.try_step, layouts.open_widget#data-step]
  lacks: A try takes the table with the call; for a table of the project run a recipe.
  words: [peak, Gaussian, Lorentzian, filter]
---

A step takes a table and settings and gives new tables. The table that went in is never changed.

- Done: a step of any module runs on tables in memory, tells how far it is, and can be stopped (`steps::run`).
- Done: the baseline by four methods, with regions left out. Its width is set in the unit of the axis. It says whether it
  settled, and warns of a band so wide that it follows it.
- Done: spikes, cut, resample, smooth, ripple, normalise, find bands, fit bands, band at a known
  place and combine scans, each with units, ranges and a sentence on when it misleads. A fit warns of bands as narrow as a spike or as wide as its region. A fit that finds no band is refused, with the way out in the reason.
- Done: the columns proposed for a step are those with the names it asks for, then those whose role suits.
- Done: a fit gives its bands as a table where that is asked for: a row for each with its errors, and how height and area
  correlate with those of the reference band. In a recipe the table goes on in the place of the curve.
- Left: bands of a fit tied to each other.
