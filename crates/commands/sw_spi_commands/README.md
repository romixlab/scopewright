# sw_spi_commands

SPI buses over the command API (`session.spi`).

Layer `commands`, builds for wasm32, no egui. `watch` opens the monitor of a bus and runs as a job until it is cancelled
(SPI-2). It never changes how the bus is configured.

- `bus`: finds the bus and opens its monitor. What the device refuses is the answer of the command.
- `frame`: a frame of the monitor as an `sw_items::SpiTransfer`.
- `place`: when a frame began and ended, from the device's clock to the session's.
- `track`: the transfers on a run of their own, shown while it is written and put on a tape at its end.

The run begins with the first transfer: a watch that saw none leaves nothing behind. Sending (SPI-3) is not written yet.
