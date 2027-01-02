---
id: FILE-41
title: Any tile and the window as SVG
status: testing
summary: A tile, a lane, the timeline, an XY view or the window goes to an SVG file whose tiles, lanes and controls have names.
code:
  - crates/ui/sw_export_ui/src/svg.rs
  - crates/ui/sw_export_ui/src/svg
  - crates/ui/sw_export_ui/src/photo.rs
  - crates/product/sw_scene_ui/src/pictures/vector.rs
  - crates/product/sw_scene_ui/src/pictures/shapes.rs
  - crates/product/sw_scene_ui/src/pictures/named.rs
  - crates/product/sw_scene_ui/src/picture_ask.rs
  - crates/product/scopewright/src/tile_picture.rs
  - crates/commands/sw_pictures/src/pictures.rs
  - crates/contracts/sw_picture_api/src/lib.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/pictures_svg.rs
  - crates/product/scopewright/tests/it/pictures_svg.rs
  - crates/ui/sw_export_ui/src/svg
related: [FILE-15, AI-33, AI-34, CAM-3]
agents:
  area: views
  can: Save a tile, a lane, the whole timeline, an XY view or the window as an SVG file in which parts have names.
  reach: [picture.save, picture.save_window]
  lacks: A file has one theme; the other one is a second file.
  words: [SVG, vector, website, report, manual, tooltip]
---

What egui painted becomes elements of an SVG: text stays text, curves and boxes stay shapes. Only what has no shapes, such as
a picture, a spectrogram or a scene drawn by the GPU, is embedded as pixels, each in its own place.

- Done: `picture.save` with a path that ends in `.svg` writes a tile, a lane, the timeline, an XY view or a robot as an SVG,
  and `picture.save_window` the whole window. Both write a PNG for any other path. A file that is there is not replaced.
- Done: who may see what is the same as for the PNG (AI-33), and so are the questions: the window asks the person each time,
  and no kept answer covers it. An area is kept as pixels, so it is saved as a PNG alone.
- Done: what a PNG blanks is not in the file: its shapes, its text and its name are cut out, not only covered.
- Done: each tile, lane and control is a group of the class `sw-tile`, `sw-lane` or `sw-control`, with its accessible name in
  `data-name`, `aria-label` and `<title>`. A page lights one up by filling its rectangle.
- Done: File, "Export a tile as a picture…", also in the palette: a tile of the window or all of it, as SVG or PNG. A tile
  that is not on screen is listed with the reason.
- Done: a file has no script, no link, no path and no name of the PC's user beside what the view itself shows.
- Limits: the size of a PNG in bytes, and the limits on elements and embedded pixels of the picture writer of eventfull.
- Themes: a file has one theme. A lane, the timeline, an XY view and a robot take it as an argument; a tile and the window have
  the one on screen. The shapes do not depend on the theme, but one file for both needs colours as variables.
- Left: colours as CSS variables with both values in one file, waveforms as single paths, and icons as outlines. They come with
  the next version of the picture writer of eventfull.
- Left: the entry in the menu of a tile's own header. vhrd_egui has no place for an entry of the app there.
- Left: pixels of an embedded picture that lie under an opaque part of the same window stay in the file. They are never of
  something that is blanked.
