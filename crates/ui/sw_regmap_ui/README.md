# sw_regmap_ui

The register and bit-field editor over a register map of `sw_regmap` (I2C-3).

- `RegisterEditor` shows every register with the value last read, and the fields of the one picked.
- It talks to no device. The panel around it takes one `RegisterRequest` at a time, sends it and hands back the answer.
- A register that was written is read back, and only then shows its new value.

Layer `ui`. The I2C commander (`sw_i2c_ui`) holds it.
