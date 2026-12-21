---
id: UART-1
title: Terminal
status: done
summary: Received bytes as text with escape codes, send, line settings.
code:
  - crates/domain/sw_uart/src/port.rs
  - crates/ui/sw_uart_ui/src/receiving.rs
  - crates/domain/sw_uart/src/terminal.rs
---

- Done: the `uart-terminal` widget, the dedicated view of `ww_uart::Uart`, sets the line, each option the port
  lacks disabled with the reason, and sends text with a line ending, hex bytes or a break through the gate
  (`sw_uart_ui`, on `sw_uart/src/port.rs`).
- Done: it opens the port's counted `rx` by path and draws what came as a terminal does, colours included, on
  alacritty_terminal; it answers the device's queries and counts lost bytes (`sw_uart_ui/src/receiving.rs`,
  `sw_uart/src/terminal.rs`).
