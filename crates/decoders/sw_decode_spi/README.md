# sw_decode_spi

SPI transfers decoded from logic lines (SPI-1): chip select, clock and data in every mode and word size.

Layer `decoders`. `DECODER` is what the app and the worker link.

- In: `sw_lines::LineBatch`, the lines `cs`, `sck`, `mosi` and `miso`. All but the clock may be missing.
- Out: `sw_items::SpiTransfer` on `transfers`, one for each time chip select is asserted, and `sw_items::LineNote` on `notes`.
- `SpiParams`: mode, bit order, word size, the polarity of chip select, the filter, and the pause that ends a transfer
  without a chip select.

Data is decided over a small window before the clock edge it is read at. A word that was not finished says how many bits
it has, and a bit whose level was not known is named as unknown.

The fuzz target is `spi_lines` in the `fuzz` folder of the repository; `tests/it/corpus.rs` replays its corpus.
