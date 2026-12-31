---
id: I2C-3
title: Register editor in the I2C tile
status: done
summary: The I2C tile reads a mapped chip's registers by name and writes them bit by bit, each read back after a write.
code:
  - crates/ui/sw_regmap_ui/src
  - crates/ui/sw_i2c_ui/src/editor.rs
tests:
  - crates/ui/sw_regmap_ui/tests/it/main.rs
  - crates/ui/sw_regmap_ui/src/editor/tests.rs
  - crates/ui/sw_i2c_ui/tests/it/registers.rs
related: [DEC-2]
agents:
  area: buses
  can: Read and write the registers of a mapped chip by name, bit by bit, in the bus tile.
  reach: [window]
  words: [register editor, bit field]
---

- Done: every register of the BQ76952, grouped as in its manual, with its last value, Read and Read all, and Write for
  Alarm Enable and Alarm Status, by a click on a bit or in hex; a refusal shows the bus's own reason. A bit the chip
  reserves cannot be written.
- Done: any register map: one to four bytes in either order, register addresses of one or two bytes. A changed bit is
  marked, and Take back returns to the value in the chip.
- Done: Read all reads registers that follow each other in one transfer of at most 32 bytes, where the map's next address
  is the next byte. When the chip refuses it, or the next address is the next register, each is read alone.
- Done: no chip is chosen by itself: a new tile shows no register and no address until the person picks a chip.
- Done: the tile shows it for the picked chip where it has a map of the app, the project or this PC, with how often
  the register picked is read (I2C-6). Another chip or map starts with nothing read.
- Done: a chip at a 10-bit address or outside 0x08 to 0x77 is added by hand and read and written by name too. A timer
  reads only a chip at 0x08 to 0x77.
- Done: a group nothing was read of is folded and its header says how many registers it has; a field above the list finds
  registers by name or address.
- Done: each transfer goes through the bus's one queue, so it stands on the bus's I2C track.
- Missing: sending subcommands; reading again on a timer is I2C-6.
