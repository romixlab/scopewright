---
id: PWR-3
title: Plug state
status: wip
summary: The board with what each pin carries, with data path, orientation, CC, SBU owner and level, header, I/O voltage.
code:
  - crates/domain/sw_portwright/src/pins.rs
  - crates/ui/sw_portwright_ui/src/pins.rs
  - crates/ui/sw_portwright_ui/src/board.rs
tests:
  - crates/ui/sw_portwright_ui/tests/it/pins.rs
media:
  - crates/ui/sw_portwright_ui/tests/snapshots/pins.png
related: [PLAT-75]
agents:
  area: power
  can: See what each pin of the dongle's plug and header carries, route SBU and set the I/O voltage.
  reach: [hub.connect, layouts.open_widget#portwright-pins]
  words: [USB-C, CC, orientation, VIO, pinout]
---

The Pins panel draws the board and the plug's front with what each pin carries, lights the copper of VBUS and USB, and says who holds the SBU pins and H1
and H2. It frees them, routes SBU to USB on a Plus board, cuts the USB data, picks the side, sets VIO and finds the
target's level.

The names and places on the board come from its KiCad file (DEV-39). It has the width of the tile, from 6 to 12 points a millimetre.

Left: starting SWD, UART, I2C or GPIO from here, and the side that an SWD session found.
