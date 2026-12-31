---
id: TL-318
title: Lane fold settings
status: done
summary: Two settings say whether timeline lanes fold to one line and how high a folded lane is.
code:
  - crates/foundation/sw_settings/src/timeline.rs
  - crates/ui/sw_timeline_ui/src/lane_folds.rs
tests:
  - crates/product/scopewright/tests/it/settings.rs
agents:
  inside: settings for the look of folded lanes
---

- Done: `timeline.fold_lanes` (on by default) puts the fold arrow in every lane's head; `timeline.folded_height` is a
  folded lane's height, 16 to 32 points, 22 by default. The Timeline page of the Settings window shows both.
- Done: a new project's timeline starts with them, and a change applies to the open timeline at once. The timeline's own
  settings set others, which the project keeps (eventfull TL-313).
