---
id: PLAT-2
title: App shell
status: done
summary: The app has four pages, Timeline, Data, Devices and Captures, whose panes sit in tiles, float or move to OS windows.
code:
  - crates/product/scopewright/src/app.rs
  - crates/product/scopewright/src/pages.rs
  - crates/product/scopewright/src/window/inspecting.rs
  - crates/ui/sw_panels/src/inspected.rs
tests:
  - crates/product/scopewright/tests/it/pages.rs
  - crates/product/scopewright/tests/it/ui.rs
  - crates/product/scopewright/tests/it/inspector.rs
media:
  - crates/product/scopewright/tests/snapshots/timeline_empty.png
related: [PLAT-21, DATA-1, TL-382]
agents:
  inside: the pages and side panels of the window, told by PLAT-9
---

On vhrd_egui's `ve_app`. Four pages: Timeline (the default), Data (DATA-1), Devices and Captures, each with tiles of its own.
A pane sits in the page's tiles, floats, or moves to an OS window: alone, or into that window's tiles. The layout saves
each place.

- The left panel's rail shows the four pages as icons (vhrd_egui CHR-36). The bottom bar's record button
  docks the Record panel there (PLAT-21, TL-286). A page icon shows the page and leaves the open tool as it was. The right panel is the
  Inspector.
- The Inspector shows the details of what was picked last in the window. A widget offers them through `sw_panels::inspected`, so
  the shell names no widget and a widget names no Inspector; the Data page is the first (DATA-1). A widget that is not drawn any
  more takes its details with it: its page left, its tile closed, another project in front. A pick never opens the panel; an act
  that is done or answered there does. A tile in an OS window of its own has no Inspector beside it.
- While nothing is picked, and on a tab beside the details, the Inspector lists what every track says at the playhead (TL-382).
- A fresh layout starts with the left panel on its rail and the right panel hidden, so the timeline has the room.
  A saved layout keeps its own (`app.rs` `options`, vhrd_egui CHR-62; test `pages.rs`).
- Pages: the rail, the View menu with Ctrl+1 to Ctrl+4, and the palette's `@` group.
- The Timeline page always holds the timeline, the Data page its list and the Devices page the device list, each a tile like any other: a
  layout without it, or a close, opens it again. The item table and the control widgets open beside the timeline.
  While nothing is recorded the timeline offers connect, open and the demo, what is not built yet disabled with the
  feature that brings it. The Timeline page keeps the id `session`, so a layout saved on the Session page opens it.
  The Data page keeps the id `library` of the page before it. The Captures page says what will appear there.
- Code: `crates/product/scopewright/src/app.rs`, `src/pages.rs`; `src/record_panel.rs`,
  `sw_inspector_ui::Inspector`, `sw_timeline_ui::take_start`. Tests: `tests/it/pages.rs`, `tests/it/ui.rs`,
  snapshots `tests/snapshots/page_*.png` and `timeline_empty.png`.
