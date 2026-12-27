# sw_regmap_ui

The register and bit-field editor over a register map of `sw_regmap` (I2C-3).

- `RegisterEditor` takes any `ChipMap`: registers of one to four bytes in either order, addresses of one or two bytes.
- It shows every register with the value last read, in groups that are folded until something of them was read, below a
  filter by name or address. It shows the bits of the one picked as cells. None is picked at the start.
- `body_with` leaves out the head with Read all, which `read_all_button` draws elsewhere. `ui_with` gives the panel a place of its own in the detail of the register picked.
- It talks to no device. The panel around it takes one `RegisterRequest` at a time, sends it and hands back the answer.
- Read all reads registers that follow each other in one transfer of at most 32 bytes, where the map's next address is
  the next byte. Otherwise it reads each alone.
- A register that was written is read back, and only then shows its new value.

Layer `ui`. The tile of an I2C bus (`sw_i2c_ui`) holds it.
