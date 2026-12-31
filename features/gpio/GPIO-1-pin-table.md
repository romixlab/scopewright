---
id: GPIO-1
title: Pin table
status: wip
summary: Mode, level, pull and speed per pin, read and set.
code:
  - crates/domain/sw_gpio/src/bank.rs
  - crates/ui/sw_gpio_ui/src/panel.rs
  - crates/ui/sw_gpio_ui/src/rows.rs
tests:
  - crates/ui/sw_gpio_ui/tests/it/gpio.rs
media:
  - crates/ui/sw_gpio_ui/tests/snapshots/gpio.png
related: [PLAT-75, TL-379, REC-25]
agents:
  area: buses
  can: Read and set mode, pull, level and speed of GPIO pins, in a panel or by the device's own commands.
  reach: [hub.connect, layouts.open_widget#gpio-bank]
  words: [pin, pull-up, output, input]
---

The GPIO panel shows one bank: a row per pin with its mode, pull, the level it drives, the level it reads and a small
lane of that over time (TL-379), with a gap while the pin is off or its reading failed. A second part has the signal level of the bank and the speed of each pin's edges. The levels are read
every 500 ms, because the device does not tell of a change by itself. A pin that another function holds keeps its row
and says who holds it, where the device names it.

- A request shows as on its way after 0.3 s (`WAIT_SHOWN` in `sw_device_panels/src/device.rs`), in every panel of a device.

Left: a button that takes a held pin back, pictures in place of the mode names, the bank's own signal level to set, and
modes, pulls and speeds of the device's own.
