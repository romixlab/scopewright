# sw_i2c_ui

The I2C commander: transactions to send, saved per device, with the register editor.

- `CommanderPanel` holds the rows of one bus: each a read, a write or a write-read of a chip, sent through the session's
  commands and saved as the bus's list (I2C-1).
- Its register view is the editor of `sw_regmap_ui`, for the chip at the address typed (I2C-3). Its reads and writes are
  the same calls, so each stands on the bus's track.
- `BusTile` is the frame of the tile that takes the commander's place piece by piece (I2C-4). Its `TileBus` is what the
  pieces share: the bus's state as one `BusState`, its file, the register maps, and the one queue that sends to it.
- `I2cWidget` puts the panel in a tab.

Layer `ui`.
