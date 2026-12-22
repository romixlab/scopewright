---
id: DEC-2
title: Register decoders
status: planned
summary: Register decoders for I2C chips, starting with the TI BQ769x2 direct commands.
code:
  - crates/foundation/sw_regmap/src
  - crates/domain/sw_commands/src/regmaps.rs
  - crates/decoders/sw_decode_bq769x2/src
  - crates/contracts/sw_items/src/registers.rs
tests:
  - crates/decoders/sw_decode_bq769x2/tests/it/main.rs
related: [I2C-3]
---
