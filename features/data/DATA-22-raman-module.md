---
id: DATA-22
title: Raman spectra as a module
status: wip
summary: A module program names the bands of a Raman spectrum and gives ratios, tube diameters and offsets, each with its source.
code:
  - crates/product/sw_raman/src
tests:
  - crates/product/sw_raman/tests/it
related: [DATA-13, DATA-14, DATA-16, DATA-20]
agents:
  area: data
  can: Name the bands of a Raman spectrum and get ratios and tube diameters, by a module program.
  reach: [data.steps.list, data.recipes.run]
  lacks: The module is built from the source, and the person has to allow it.
  words: [carbon nanotube, graphene, D/G, silicon]
---

The app has steps for any curve and knows nothing of Raman spectra. The module takes over after a fit, with the table of
bands that the fit gives.

- Done: wavelengths become Raman shifts and back. The laser comes from the table or the setting and is never guessed.
- Done: a check against the line of silicon gives the offset of the axis. Taking it away is a step of its own, off until set.
- Done: bands of carbon and silicon get a name, why they have it and what else they can be. One it does not know has none.
- Done: D/G by height and by area with errors, and the size of crystallites, in the range of its formula only.
- Done: the diameter of a tube for each RBM (radial breathing mode) by one of five published relations or own constants.
- Done: every note names the author, the year and the DOI of its formula. The README has them all with their ranges.
- Done: `just raman-module` puts it into the person's folder of modules.
- Left: wavelengths in air. They count as those in vacuum.
