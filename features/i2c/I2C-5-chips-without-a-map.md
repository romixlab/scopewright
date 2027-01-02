---
id: I2C-5
title: Chips without a map, and map files
status: wip
summary: A chip without a register map shows as a grid of bytes, and named bytes become a map file.
code:
  - crates/foundation/sw_regmap/src/chip_map.rs
  - crates/foundation/sw_regmap/src/limits.rs
  - crates/foundation/sw_regmap/src/file/mod.rs
  - crates/ui/sw_i2c_ui/src/grid.rs
  - crates/ui/sw_i2c_ui/src/naming.rs
  - crates/commands/sw_library/src/regmaps.rs
  - crates/domain/sw_i2c/src/maps.rs
tests:
  - crates/foundation/sw_regmap/tests/it/chip_map.rs
  - crates/foundation/sw_regmap/tests/it/file.rs
  - crates/ui/sw_i2c_ui/tests/it/grid.rs
related: [I2C-3, I2C-4]
agents:
  area: buses
  can: List the register maps of chips, and make one by naming the bytes of a chip in the bus tile.
  reach: [library.regmaps, library.regmap, window]
  words: [datasheet, register map]
---

- Done: `ChipMap` holds a map that a file can fill: registers of one to four bytes in either order, register addresses of
  one or two bytes, a divisor, and how to tell the chip. Every built-in map converts to it.
- Done: `library.regmaps` and `library.regmap` tell all of that, and where a map comes from.
- Done: the reader and the writer of map files, each mistake refused with its line; fuzzed, its corpus replayed by a test.
- Done: the library lists the maps of the project, of this PC and of the app, in this order for one id.
- Done: the grid of a chip without a map, and naming its bytes, which writes a map of the project.
- Done: a register of a map of the project or of this PC can be read on a timer (I2C-6).
- Missing: the grid of a chip with register addresses of two bytes.
