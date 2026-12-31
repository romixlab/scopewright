# sw_spi

SPI buses: the frames a monitor saw and the transfers of a track, told as text.

Layer `domain`, builds for wasm32, no egui. 

- `FrameDescriber` tells a frame (`ww_spi::SpiFrame`) by its bytes out and in, in hex. Its fields `out`, `in`,
  `length` and `truncated` are what a filter, the event table and the histogram read.
- `TransferDescriber` tells an `sw_items::SpiTransfer`: decoded from lines, watched, or sent (SPI-1).
- `NoteDescriber` tells what the filter before a decoder of lines took out.

- `bus_call` and `transcribe` turn a call of `transfer`, `write` or `transaction` and its answer into the transfers of the
  bus's track (SPI-3). `data_args` and `ops_args` lay out the arguments of such a call.

A panel is not written yet.
