---
id: DEC-9
title: UART and I2C from logic lines
status: planned
summary: Decoders on digital lanes that read UART bytes and I2C transactions.
code:
  - crates/decoders/sw_decode_uart_lines/src
  - crates/decoders/sw_decode_i2c_lines/src
related: [DEC-8, UART-1, I2C-2]
---

- UART: each bit is a majority of points around its middle, and timing starts anew at each start bit. A wrong stop bit is a
  framing error.
- I2C: start and stop count only while SCL was high for the filter's time, 50 ns by itself.
- Both give the items of the UART and I2C tracks there are.
