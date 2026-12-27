# sw_i2c_ui

The tile of an I2C bus: its power, chips, registers and transactions.

- `BusTile` is the tile. Its pieces, each in a file of its own, share one `TileBus`: the bus's state as one `BusState`,
  its file in the project, the register maps, and the one queue that sends to the bus (I2C-4).
- The wires and their power stand on top, over two columns; under 700 points everything stands below each other.
- The left column has the chips and the registers of the one picked. A chip with a map shows the editor of
  `sw_regmap_ui` (I2C-3), one without a map a grid of bytes that a person can name (I2C-5). Registers read on a timer
  show as a chart (I2C-6).
- The right column sends one transaction, shows the last ones on the bus, and keeps a list for the bus in the project.
  Lists kept on this PC by older versions show there too (I2C-1).
- `I2cWidget` puts the tile in a tab. Its kind is still `i2c-commander`, the name of the view before it, so that saved
  layouts open.

Layer `ui`.
