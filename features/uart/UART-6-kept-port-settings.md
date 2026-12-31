---
id: UART-6
title: Port settings kept on this PC
status: done
summary: The line settings that worked and the options of each serial port come back when it is opened again.
code:
  - crates/domain/sw_uart/src/kept.rs
  - crates/domain/sw_uart/src/screen.rs
  - crates/ui/sw_uart_ui/src/keeper.rs
  - crates/ui/sw_uart_ui/src/head.rs
tests:
  - crates/domain/sw_uart/src/kept.rs
  - crates/ui/sw_uart_ui/tests/it/tile.rs
related: [UART-5]
agents:
  inside: how a terminal comes back with the last settings of its port
---

- Kept per port in `terminals.json` of the library folder, by product, serial number and port; by the hub's key for a
  device without a serial number. At most 256 ports: the one opened longest ago goes first. No project holds them.
- The line settings are kept once the port took them. A port never opened starts at 115 200 Bd 8N1.
- The options: what Enter sends (CR), local echo (off), the time before each line (off), bytes as hex (off), and a
  wait after each line (0 ms).
- The echo is off while bytes show as hex.
