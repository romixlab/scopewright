---
id: UART-1
title: Terminal
status: done
summary: Received bytes as text with escape codes, send, line settings.
code:
  - crates/domain/sw_uart/src/port.rs
  - crates/ui/sw_uart_ui/src/receiving.rs
  - crates/ui/sw_uart_ui/src/screen.rs
related: [UART-5, UART-6]
agents:
  area: buses
  can: Read a UART in a terminal and send it text, bytes or a break, also by the device's own commands.
  reach: [layouts.open_widget#terminal, layouts.open_widget#uart-terminal, hub.connect]
  words: [serial console, baud rate, RS-232]
---

- Done: the `uart-terminal` widget, the dedicated view of `ww_uart::Uart`, sets the line, each option the port
  lacks disabled with the reason, and sends text with a line ending, hex bytes or a break through the gate
  (`sw_uart_ui`, on `sw_uart/src/port.rs`).
- Done: it opens the port's counted `rx` by path and draws what came as a terminal does, colours included, with
  `ve_terminal`; it answers the device's queries and counts lost bytes (`sw_uart_ui/src/receiving.rs`, `screen.rs`).
- A device's text gets no clipboard, title, status or links (`ve_terminal::Access::DEVICE`).
- Done: a key typed on the screen goes to the port as the terminal encodes it, one request at a time with 64 KiB
  waiting at most; bytes that are not sent are counted and the reason is said (`Outbox` in `screen.rs`, `panel.rs`).
- Done: the terminal reads the port together with the Record panel, recordings and agents (DEV-37). Why receiving
  stopped stays in the status line until the stream was open for 2 s; the line keeps its height.
- Done: text is selected, copied, pasted and found on its screen with the keys of an agent's tile (`ve_terminal`).
- The Terminal tile (UART-5) opens a port in one step; this widget stays the dedicated view and for saved layouts.
