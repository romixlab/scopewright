---
id: DATA-3
title: Viewers of files
status: wip
summary: Pictures, text and Markdown open in the app; any other file shows its bytes.
code:
  - crates/ui/sw_data_ui/src/viewers
  - crates/domain/sw_modules/src/viewers.rs
tests:
  - crates/ui/sw_data_ui/tests/it/viewers.rs
agents:
  area: data
  can: Show a picture, a text or the bytes of a file of the project in a tile.
  reach: [layouts.open_widget#data-entry]
  lacks: WebP, TIFF and GIF are kept but not drawn.
  words: [image, Markdown, hex, viewer]
---

- Done: pictures (PNG, JPEG), text, Markdown and bytes. A large picture waits for a click; a note loads nothing from the web.
- Done: text and bytes are read as they are scrolled to, so the size of a file does not matter.
- Done: each viewer declares its files in `sw_modules`, so the import window and File, Import know them too (FILE-26).
- Left: WebP, TIFF and GIF are kept and not drawn; the import window says so.
- Left: a picture with a side over 8192 pixels, and a photo turned by its Exif orientation; both need eventfull's decoder.
- Left: the page opens it, once the project's store answers the commands of the area `data`.
