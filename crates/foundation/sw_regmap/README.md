# sw_regmap

Register maps of chips as data: registers, bit fields, enumerations and scaling, read by decoders and by the
register editor.

- `MAPS` holds every map, each under its id. A map lists the chip's registers and the commands it takes.
- `Register::text` writes a value as a person reads it: `3.700 V`, `SCD, CUV`. `Register::from_bus` and
  `Register::to_bus` turn the bytes of the bus into the value and back.
- `BQ769X2` covers TI's battery monitor BQ76952: the direct commands with their bits, and the subcommands by name. Its
  source is the chip's Technical Reference Manual, SLUUBY2B; `tests/it/manual.rs` compares the two. The BQ76942 and
  BQ769142 have manuals of their own, which the map was not checked against.
- `ChipMap` is the wider form a file can fill: one to four bytes in either order, a divisor, two-byte register
  addresses, and a check that tells the chip (I2C-5). Every map of `MAPS` converts to it.
- `file::parse` and `file::text` (feature `std`) read and write a map as TOML; the module's docs show every key (I2C-5).
- `chips_at` lists the chips that usually sit at an I2C address (I2C-4).

A new map is a file with the registers in rising order, and its line in `MAPS`. The tests hold every map to the order
and to the limits of `library.regmap`.

Layer `foundation`. `no_std` with `alloc`, so a map also serves firmware and sandboxed decoders.
