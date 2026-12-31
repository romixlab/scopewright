# sw_decode_i2c_lines

I2C transactions decoded from logic lines: starts and stops, addresses, bytes and who acknowledged (DEC-9).

Layer `decoders`, `no_std`. Written so far: the lines it reads (`I2C_LINES`) and its parameters (`I2cParams`), checked. The
decoder itself is not written yet, so the app does not list it.
