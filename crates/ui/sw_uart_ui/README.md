# sw_uart_ui

The UART terminal: received text with escape codes, send, line settings.

Layer `ui`. The `uart-terminal` widget is the dedicated view of `ww_uart::Uart`: the device view opens it on a port
(`uart[0]`). Its bars set the line: rate, frame, mode, the pins' voltage and back-feed. An option the port can't take
is shown disabled with the reason.

They send text with a line ending, hex bytes, or a break. Every request goes through the session's commands, as an
agent's would.
