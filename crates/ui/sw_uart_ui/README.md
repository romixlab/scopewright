# sw_uart_ui

Terminals on serial ports: a list of every port and a shell, received text with escape codes, send, line settings.

Layer `ui`. The `uart-terminal` widget is the dedicated view of `ww_uart::Uart`: the device view opens it on a port
(`uart[0]`). Its bars set the line: rate, frame, mode, the pins' voltage and back-feed. An option the port can't take
is shown disabled with the reason.

The Terminal tile (`terminal`, UART-5) opens in one step: a list of a shell on this PC and every serial port of the
connected devices, then the port under a head of one row with the baud rate, Record and the options. It connects the
device where the person asked for it, and goes on once a device that was away is back. The line settings and options of
each port are kept on this PC (UART-6).

The bars send text with a line ending, hex bytes, or a break. Every request goes through the session's commands, as an
agent's would.
