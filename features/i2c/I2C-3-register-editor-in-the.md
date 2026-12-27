---
id: I2C-3
title: Register editor in the commander
status: done
summary: The commander's register view reads a chip's registers by name and writes them bit by bit, each read back after a write; BQ76952 for now.
code:
  - crates/ui/sw_regmap_ui/src
  - crates/ui/sw_i2c_ui/src/registers.rs
tests:
  - crates/ui/sw_regmap_ui/tests/it/main.rs
  - crates/ui/sw_regmap_ui/src/editor/tests.rs
  - crates/ui/sw_i2c_ui/tests/it/main.rs
related: [DEC-2]
---

- Done: every register of the BQ76952, grouped as in its manual, with its last value, Read and Read all, and Write for
  Alarm Enable and Alarm Status, by a click on a bit or in hex; a refusal shows the bus's own reason. A bit the chip
  reserves cannot be written.
- Done: any register map: one to four bytes in either order, register addresses of one or two bytes. A changed bit is
  marked, and Take back returns to the value in the chip.
- Done: Read all reads registers that follow each other in one transfer of at most 32 bytes, where the map's next address
  is the next byte. When the chip refuses it, or the next address is the next register, each is read alone.
- Done: no chip is chosen by itself: a new tile shows no register and no address until the person picks a chip.
- Done: each transfer goes out as a row's does, so it stands on the bus's I2C track.
- Missing: sending subcommands; reading again on a timer is I2C-6.
