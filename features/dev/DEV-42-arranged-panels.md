---
id: DEV-42
title: Panels arranged by hand
status: testing
summary: The parts of a panel file stand on a grid or freely in points, and a person moves and resizes them.
code:
  - crates/domain/sw_panel_files/src/place.rs
  - crates/ui/sw_panel_files_ui/src/arrange.rs
  - crates/ui/sw_panel_files_ui/src/moves.rs
  - crates/ui/sw_panel_files_ui/src/draw.rs
  - crates/ui/sw_panels/src/project_file.rs
tests:
  - crates/ui/sw_panel_files_ui/tests/it/arranging.rs
agents:
  area: devices
  can: "Place the parts of a panel: cells of a grid, or points of a free area."
  reach: ["data.put_file"]
  words: [layout, board, canvas, tile, arrange]
---

A panel file (DEV-41) has two groups that give each part its place. In a `grid` a part covers cells of up to 24 columns. In a
`free` area it has a place and a size in points. The words are those of `ww_panel`. The boards come from `ve_board` and
`ve_board_ui` of vhrd_egui.

- **The lock.** "Arrange" on the head of the panel unlocks the parts. It is off when a panel opens. While it is on, no widget
  acts.
- **By pointer.** A part is dragged by any place and resized at its edges and corners. The neighbours show where they will go
  before the drop. They get smaller first, then give way. A part dropped on one of its size trades places with it. Gaps in a
  grid close upward. In a free area a part snaps to the edges and centres of the others.
- **By keyboard.** Arrow keys move the part that has the keyboard, and Shift with them resizes it. Tab goes to the next part.
  Esc takes a drag back.
- **The file.** Each step writes the same file as an edit by hand does. Only the words of the places change: comments, order and
  spaces stay. Each step is one undo step of the project. The file is read before each write, so another edit stays.
- **An error in the file** switches arranging off. The lock says why until the file is good again.
- **A narrow tile** packs a grid into half or a quarter of its columns and does not change the file. A grid whose parts are
  arranged shows all its columns. Only where one would be narrower than 24 points it stays packed, and no part can be moved.
- **A part higher than its place** scrolls in it. A chart fills its place.

DEV-43 adds and removes parts by hand, and arranges a grid or a free area inside a part of another one.
