---
id: UART-5
title: Terminal tile
status: done
summary: One tile opens a shell or any serial port from one list, and typing goes to it at once.
code:
  - crates/ui/sw_uart_ui/src/tile.rs
  - crates/ui/sw_uart_ui/src/pick.rs
  - crates/ui/sw_uart_ui/src/ports.rs
  - crates/ui/sw_uart_ui/src/head.rs
  - crates/ui/sw_uart_ui/src/live.rs
  - crates/ui/sw_uart_ui/src/connecting.rs
  - crates/ui/sw_uart_ui/src/recording.rs
  - crates/ui/sw_panels/src/terminals.rs
  - crates/product/scopewright/src/terminals.rs
tests:
  - crates/ui/sw_uart_ui/tests/it/tile.rs
  - crates/product/scopewright/tests/it/terminals.rs
related: [UART-1, UART-6, AI-38, DEV-37]
agents:
  inside: how the terminal tile that UART-1 tells opens a port or a shell
---

- The menu, the command palette and the Agent panel open "Terminal": a list of a shell on this PC and every serial port
  of the devices the hub finds, by product, port and role. A click or Enter opens a row in the tile. The row opened last
  is marked, else the only port.
- The palette has an entry per port ("Terminal: ..."), which `$` narrows to. A device's card and its UART in the tree
  have "Open terminal". A port with a terminal open brings that tile to the front, in whichever window it is.
- A device that is not connected is connected first where the person opened the terminal. A tile of a saved layout, or
  one an agent opened, has a Connect button instead.
- The head is one row: the baud rate, Record, the options, and in the room left what is to say of the port.
- Each opening of the port sets its line, then reads it. Another rate or option leaves the text as it is.
- A device that goes away leaves its text; the terminal goes on by itself once it is back. One the person disconnected
  stays so.
- A paste is sent line by line at the pace of the port, with a wait after each line where one is set.
- Record records the port with the commands of the Record panel (REC-21); the terminal reads on beside it.
- A device's text gets no clipboard, title or links (`ve_terminal::Access::DEVICE`).
- Not listed: a device mounted into the session past the hub, as the demo's dongle. Its UART opens from the tree.
