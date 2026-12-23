---
id: PLAT-76
title: Panel cards and steady numbers
status: testing
summary: Every control of a bar or panel shows the same card on hover, and a live number that changes moves nothing beside it.
code:
  - crates/ui/sw_audio_in_ui/src/numbers.rs
tests:
  - crates/ui/sw_audio_in_ui/tests/it/columns.rs
related: [DEV-20]
---

- The card is vhrd_egui's `ve_theme::Tip`: the control's name, its key or value, what a click does, and while
  it is off "Off:" with the reason.
- A live number is a `ve_dash::Reading` over `exact_units`' `Field`: sign, digits and unit keep their columns. Without a
  value it is a dash with the unit.
- Audio input (DEV-20): levels, clock error, rate and residual, queue, frames, position and the take's size.
