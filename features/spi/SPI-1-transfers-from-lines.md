---
id: SPI-1
title: SPI transfers from logic lines
status: wip
summary: A decoder on digital lanes reads SPI transfers, each word at its place.
code:
  - crates/contracts/sw_items/src/spi.rs
  - crates/contracts/sw_items/src/spi_text.rs
  - crates/decoders/sw_decode_spi/src
  - crates/domain/sw_spi/src/transfer.rs
  - crates/domain/sw_spi/src/cut.rs
tests:
  - crates/decoders/sw_decode_spi/tests/it/main.rs
  - crates/tests/sw_commands_tests/tests/it/logic.rs
  - fuzz/fuzz_targets/spi_lines.rs
related: [DEC-8, LA-1, SPI-2]
agents:
  area: buses
  can: Decode SPI transfers from digital lanes of clock, data and chip select.
  reach: [session.sources.attach_lines#spi, library.decoder]
  words: [MOSI, MISO, SCLK, CS, CPOL, CPHA]
---

- Chip select, clock and both data lines are channels of the person's choice. Only the clock is needed.
- Modes 0 to 3, either bit order, words of 1 to 32 bits, chip select active high or low.
- Without a chip select a transfer ends where the clock pauses: eight usual half periods, or a time that is set.
- Each word tells when its first and last bit was read, and whether a short pulse was taken out inside it.
- A word that is not finished says how many bits it has. A bit read from an unknown level is unknown, never 0.
- Data is decided over the last quarter of a half period before the clock's edge.
- A transfer whose begin or end was not recorded says so. One of more than 512 words goes on in the next item.
- A transfer is labelled by its words out and in. On a narrow span both sides are cut to the words that fit, `out 9F…, in FF…`.
- Noise: pulses up to 11 % of a half period, one in each half period, are read without an error.
