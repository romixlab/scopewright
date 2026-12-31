# sw_decode_uart_lines

UART characters decoded from logic lines: each bit by a majority around its middle (DEC-9).

Layer `decoders`, `no_std`. Written so far: the line it reads (`UART_LINES`) and its parameters (`UartParams`), checked. The
decoder itself is not written yet, so the app does not list it.
