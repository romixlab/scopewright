---
id: DEC-2
title: Register decoders
status: wip
summary: Register decoders for I2C chips; the first names the registers and subcommands of a TI BQ769x2 and reads their values.
code:
  - crates/foundation/sw_regmap/src
  - crates/commands/sw_library/src/regmaps.rs
  - crates/decoders/sw_decode_bq769x2/src
  - crates/contracts/sw_items/src/registers.rs
tests:
  - crates/decoders/sw_decode_bq769x2/tests/it/main.rs
  - crates/foundation/sw_regmap/tests/it/main.rs
  - crates/foundation/sw_regmap/tests/it/manual.rs
related: [I2C-3]
agents:
  area: buses
  can: Decode the I2C traffic of a BQ76952 battery monitor into named registers and values.
  reach: [session.sources.attach_decoder#bq769x2]
  lacks: The lane shows no text for these items.
  words: [BMS, battery, TI]
---

- Done: the register map of the BQ76952 (`sw_regmap`), held to the tables of its manual SLUUBY2B by tests, served by
  `library.regmaps` and `library.regmap`.
- Done: the decoder writes an item per register or subcommand with its name, its value in words and its checksum
  checked; fuzzed, its corpus replayed by a test.
- Missing: the items have no describer yet, so a track shows none of their texts.
- Missing: the BQ76942 and BQ769142 checked against their own manuals.
- Missing: sending SHUTDOWN, RESET and the other subcommands, asking first where power or data goes.
- Missing: the CRC mode some parts start in, a chip at another address than 0x08, the data of each subcommand by field.
