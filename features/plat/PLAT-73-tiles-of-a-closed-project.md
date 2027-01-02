---
id: PLAT-73
title: A closed project's tiles, an untouched untitled project
status: done
summary: Closing a project closes its tiles; a project opened or made replaces an untitled one nobody touched.
code:
  - crates/ui/sw_linked_ui/src/linked.rs
  - crates/product/scopewright/src/window.rs
  - crates/commands/sw_commands/src/window.rs
  - crates/commands/sw_commands/src/opening.rs
  - crates/commands/sw_commands/src/process.rs
  - crates/commands/sw_commands/src/state.rs
tests:
  - crates/product/scopewright/tests/it/closed_tiles.rs
  - crates/product/scopewright/tests/it/replaced.rs
  - crates/tests/sw_commands_tests/tests/it/tabs.rs
  - crates/tests/sw_commands_tests/tests/it/layouts.rs
related: [PLAT-8, DEV-27]
agents:
  inside: which tiles close with a project
---

- A closed project's tiles close with it, on every page and in every window: its own timelines and device panels
  (PLAT-8), and tables, histograms, XY views and bound spectra of its tracks among another project's tiles. The other
  projects' tiles stay. The only project's close leaves the timeline and the device panels to the empty one after it.
- The tiles of agents and shells belong to the app: they stay and run on (AI-25).
- A tile whose project is not open, such as one an old layout brings back, stays and says that no open project holds
  what it shows. One whose tape was removed stays too, since an undo brings the tape back.
- A project opened, also from File, Recent, or a new one takes the place of the untitled project the person was on while
  that is untouched: no recording, opened file, comment or marker, no name and no colour of its own, no comparison.
- The untouched project closes before the opened one is laid out. A device API view (DEV-27) open meanwhile does not
  keep it: the view goes on in the project in front, unless that one brings a layout of its own.
