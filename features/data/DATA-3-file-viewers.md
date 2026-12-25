---
id: DATA-3
title: Viewers of files
status: wip
summary: Pictures, text and Markdown open in the app; any other file shows its bytes.
code:
  - crates/ui/sw_data_ui/src/viewers
tests:
  - crates/ui/sw_data_ui/tests/it/viewers.rs
---

- Done: pictures (PNG, JPEG), text, Markdown and bytes. A large picture waits for a click; a note loads nothing from the web.
- Done: text and bytes are read as they are scrolled to, so the size of a file does not matter.
- Left: a picture with a side over 8192 pixels, and a photo turned by its Exif orientation; both need eventfull's decoder.
- Left: the page opens it, once the project's store answers the commands of the area `data`.
