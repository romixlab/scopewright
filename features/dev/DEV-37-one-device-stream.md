---
id: DEV-37
title: One device stream for every reader
status: done
summary: The app opens a device's stream once, however many tiles, levels, recordings and agents read it, and each gets every item.
code:
  - crates/domain/sw_devices/src/shared.rs
  - crates/domain/sw_devices/src/shared/kept.rs
  - crates/domain/sw_devices/src/shared/reader.rs
  - crates/commands/sw_commands/src/acting.rs
tests:
  - crates/domain/sw_devices/tests/it/one_stream.rs
  - crates/tests/sw_commands_tests/tests/it/uart.rs
  - crates/product/scopewright/tests/it/record_panel.rs
related: [DEV-5, UART-1, REC-1, REC-2]
agents:
  inside: how several readers share a stream of a device
---

- A device has one reader per counted stream: a second open ends the first. `SharedStreams` stands before every
  device of a session, under the gate, so whoever opens or resumes a stream joins the one that is open.
- A reader that joins later starts at the newest item. One that resumes at a position gets what is still kept, then a
  gap that counts the rest.
- `SHARED_ITEMS_MAX` items and `SHARED_BYTES_MAX` bytes are kept for slow readers. A reader further behind gets a gap
  with the count of what it missed; the others lose nothing.
- The last reader that goes closes the stream on the device. An end or an error of the device goes to every reader,
  with its kind, and the next open asks the device anew.
- An open with other arguments goes to the device as an open of its own.
- Sound cards share their input themselves and are left out; an observation is shared by the connection.
