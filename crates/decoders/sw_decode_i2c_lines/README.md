# sw_decode_i2c_lines

I2C transactions decoded from logic lines (DEC-9): starts and stops, addresses, bytes and who acknowledged.

Layer `decoders`, `no_std`. `DECODER` is what the app and the worker link.

- In: `sw_lines::LineBatch`, the lines `scl` and `sda`. Both are needed.
- Out: `sw_items::I2cCall` on `transactions`, the item of the tracks of I2C calls, so a decoder of a chip reads both; and
  `sw_items::LineNote` on `notes`.
- `I2cParams`: the filter, 50 ns by itself. Shorter pulses are taken out. A start or stop counts only where SCL is high for
  that long before and after it.

A call lasts from its start to its stop, with a part for each repeated start. The item names one chip and one outcome, so a
repeated start begins a new call where it addresses another chip, or follows a byte that nobody acknowledged.

A bit is the level SDA had for most of the time SCL was high. A call ends as `Failed`, with the reason, when:

- a bit or the clock is not known; the bit is named;
- a stop or a start comes inside a byte;
- samples are missing, or the recording ends, before its stop;
- it has more than 16 parts, or a part more than 512 bytes: the rest is left out.

An address that is not known shows as 0x00, and the error says so. Bits before the first start, and those after a gap, are
not written: nothing tells which chip they are for. An item has no mark for a pulse taken out inside it; the notes count
them.

The fuzz target is `i2c_lines` in the `fuzz` folder of the repository; `tests/it/corpus.rs` replays its corpus.
