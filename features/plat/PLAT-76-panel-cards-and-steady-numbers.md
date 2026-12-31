---
id: PLAT-76
title: Panel cards and steady numbers
status: testing
summary: Every control of a bar or panel shows the same card on hover, and a live number that changes moves nothing beside it.
code:
  - crates/ui/sw_audio_in_ui/src/numbers.rs
  - crates/ui/sw_i2c_ui/src/tile.rs
  - crates/ui/sw_uart_ui/src/bars.rs
  - crates/ui/sw_timeline_ui/src/spectrum/plot.rs
  - crates/ui/sw_tree_ui/src/stream.rs
  - crates/ui/sw_session_ui/src/keep/ram.rs
tests:
  - crates/ui/sw_record_ui/tests/it/meter.rs
  - crates/ui/sw_i2c_ui/tests/it/main.rs
  - crates/ui/sw_uart_ui/tests/it/main.rs
  - crates/ui/sw_tree_ui/tests/it/requests.rs
related: [REC-2, REC-11]
agents:
  inside: how hover cards and live numbers look
---

- The card is vhrd_egui's `ve_theme::Tip`: the control's name, its key or value, what a click does, and while
  it is off "Off:" with the reason. A row that is off as a whole shows one card, not one per control as well.
- `clippy.toml` refuses egui's `on_hover_text` and `on_disabled_hover_text`. A card with pictures or parts of its own stays
  an `on_hover_ui`.
- A live number is a `ve_dash::Reading` over `exact_units`' `Field`: sign, digits and unit keep their columns. Without a
  value it is a dash with the unit.
- Record panel (REC-2, REC-11): levels, clock error, rate and residual, queue, frames, position and the take's size.
- The Spectrum view (TL-291): the readout has one width over the whole axis, `0.991 kHz  −31.4 dBFS`; a linear frequency
  axis has one prefix, a log one a prefix per decade.
- A watched stream: its items and their rate, a dash until there is one. The bottom bar: the share of the RAM limit.
