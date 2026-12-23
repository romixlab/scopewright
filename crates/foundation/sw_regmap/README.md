# sw_regmap

Register maps of chips as data: registers, bit fields, enumerations and scaling, read by decoders and by the
register editor.

- `MAPS` holds every map, each under its id. A map lists the chip's registers and the commands it takes.
- `Register::text` writes a value as a person reads it: `3.700 V`, `SCD, CUV`. `Register::from_bus` and
  `Register::to_bus` turn the bytes of the bus into the value and back.
- `BQ769X2` covers TI's battery monitors BQ76952, BQ76942 and BQ769142: the direct commands with their bits, and the
  subcommands by name. Its source is the BQ76952 Technical Reference Manual, SLUUBY2B, chapter 12.

A new map is a file with the registers in rising order, and its line in `MAPS`. The tests hold every map to the order
and to the limits of `library.regmap`.

Layer `foundation`. `no_std` with `alloc`, so a map also serves firmware and sandboxed decoders.
