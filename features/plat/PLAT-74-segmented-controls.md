---
id: PLAT-74
title: Button groups as segmented controls
status: done
summary: Every group of buttons is one piece, vhrd_egui's segmented control, and the bottom bar's transport is its transport widget.
code:
  - crates/ui/sw_timeline_ui/src/transport/bar.rs
  - crates/ui/sw_timeline_ui/src/spectrum/plot.rs
  - crates/ui/sw_tree_ui/src/header.rs
  - crates/ui/sw_tree_ui/src/label.rs
  - crates/ui/sw_tree_ui/src/stream.rs
  - crates/ui/sw_uart_ui/src/bars.rs
  - crates/ui/sw_panels/src/take_layout.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/transport.rs
  - crates/ui/sw_tree_ui/tests/it/tree.rs
  - crates/ui/sw_uart_ui/tests/it/main.rs
media:
  - crates/ui/sw_uart_ui/tests/snapshots/uart_terminal.png
related: [TL-286]
agents:
  inside: how groups of buttons look
---

- The picked or switched-on segment has a tint and an underline (`ve_theme::segments`).
- The transport shows the playhead on a strip along the session, green while it plays (`ve_theme::transport`).
- The record button is a light without a word: grey while nothing records, red while any open session does.
- UART's send bar picks text or hex with one click. A stream's Pause stays pressed while the stream is paused.
