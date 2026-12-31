# sw_decode_uart_lines

UART characters decoded from logic lines: each bit by a majority around its middle (DEC-9).

Layer `decoders`, `no_std`. It reads one line (`UART_LINES`) as `UartParams` say: baud rate, 5 to 8 data bits, parity, stop
bits, an inverted line and the filter of short pulses. `DECODER` writes a `ww_uart::RxChunk` of one byte for each character,
so everything that reads the bytes of a device's UART reads these too, and `sw_items::LineNote`s on the line.

- Time starts at the falling edge of each start bit. Seven points around the middle of a bit decide it by majority.
- A character without its stop bit has a framing error, one that is low throughout is a break. The next one starts at the
  first falling edge after the line was high again.
- A character with a level that is not known is left out, and a note counts it. So is one cut by a gap or by an end.
- A line that is recorded, or known again, from the middle of a character on may give wrong characters until it rests once.
