# sw_spi

SPI buses: the frames a monitor saw, told as text.

Layer `domain`, builds for wasm32, no egui. Written so far, a frame as a person and an agent read it (AI-20):

- `FrameDescriber` tells a frame (`ww_spi::SpiFrame`) by its bytes out and in, in hex. Its fields `out`, `in`,
  `length` and `truncated` are what a filter, the event table and the histogram read.

Transfers from the app and a panel are not written yet.
