---
id: DEC-9
title: UART and I2C from logic lines
status: wip
summary: Decoders on digital lanes that read UART bytes and I2C transactions.
code:
  - crates/decoders/sw_decode_uart_lines/src
  - crates/decoders/sw_decode_i2c_lines/src
tests:
  - crates/decoders/sw_decode_uart_lines/tests/it/main.rs
  - crates/decoders/sw_decode_i2c_lines/tests/it/main.rs
  - crates/tests/sw_commands_tests/tests/it/i2c_lines.rs
  - crates/tests/sw_commands_tests/tests/it/uart_lines.rs
  - fuzz/fuzz_targets/i2c_lines.rs
  - fuzz/fuzz_targets/uart_lines.rs
related: [DEC-8, UART-1, I2C-2]
agents:
  area: buses
  can: Decode UART characters or I2C calls from channels of digital lanes.
  reach: [session.sources.attach_lines#uart, session.sources.attach_lines#i2c]
  words: [logic analyzer, serial, SDA, SCL]
---

- UART: each bit is a majority of 7 points around its middle, and timing starts anew at each start bit. The start bit is
  checked again at its middle.
- Every character is an item of its own, from its start bit to its stop bit. It is a chunk of one byte, as a UART of a device
  gives them, so what reads those reads it too.
- A wrong parity bit is a parity error, a low stop bit a framing error, and a line that is low throughout a break. The next
  character starts at the first falling edge after the line was high again.
- A character with an unknown level, or cut by a gap, is left out. The track of notes counts them.
- The baud rate, 5 to 8 data bits, parity, stop bits, an inverted line and the filter are parameters. 9 data bits are refused
  with the reason, as an item holds bytes.
- A line recorded from the middle of a character on may give wrong characters until it rests once.
- I2C: a call from start to stop, a part for each repeated start; 7 and 10 bit addresses. A repeated start for another chip,
  or after a byte nobody acknowledged, begins a new call.
- I2C: a start or stop counts only where SCL is high for the filter time before and after it, 50 ns by itself. A bit is the
  level SDA had for most of the high clock. An unknown bit, a cut by a gap or the end, and a call past 16 parts of 512 bytes
  end as failed with the reason.
- Both give the items of the UART and I2C tracks there are.
