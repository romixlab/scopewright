---
id: I2C-5
title: Chips without a map, and map files
status: wip
summary: A chip without a register map shows as a grid of bytes, and named bytes become a map file.
code:
  - crates/foundation/sw_regmap/src/chip_map.rs
  - crates/foundation/sw_regmap/src/limits.rs
  - crates/domain/sw_i2c/src/maps.rs
tests:
  - crates/foundation/sw_regmap/tests/it/chip_map.rs
related: [I2C-3, I2C-4]
---

- Done: `ChipMap` holds a map that a file can fill: registers of one to four bytes in either order, register addresses of
  one or two bytes, a divisor, and how to tell the chip. Every built-in map converts to it.
- Done: `library.regmaps` and `library.regmap` tell all of that, and where a map comes from.
- Missing: the reader of map files, the maps of the project and of this PC in the library, the grid, and naming bytes.
