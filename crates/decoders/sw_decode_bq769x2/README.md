# sw_decode_bq769x2

Texas Instruments BQ769x2 battery monitors: direct commands and subcommands decoded from I2C transactions.

- Input: the calls of one I2C bus (`sw_items::i2c::I2cCall`). Only calls to 0x08, the chip's factory address, are read.
- Output: a `sw_items::registers::RegisterAccess` per register or subcommand, with its name and its value in words from
  the map in `sw_regmap`.
- Checksums of subcommand data are checked when all the data was seen. The chip's CRC mode is not read.

`tests/it/script.rs` turns bytes into calls. The fuzz target `bq769x2` in `fuzz/` runs it, and a test replays the
corpus.

Layer `decoders`. `DECODER` is what the app and the worker link (DEC-2).
