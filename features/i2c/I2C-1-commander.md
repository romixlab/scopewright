---
id: I2C-1
title: Commander
status: done
summary: Read, write and write-read transactions, saved per device.
code:
  - crates/ui/sw_i2c_ui/src/line.rs
  - crates/ui/sw_i2c_ui/src/saved.rs
  - crates/ui/sw_i2c_ui/src/on_pc.rs
  - crates/domain/sw_i2c/src/call.rs
  - crates/commands/sw_library/src/library.rs
  - crates/domain/sw_i2c/src/shelf.rs
tests:
  - crates/ui/sw_i2c_ui/tests/it/line.rs
related: [I2C-4]
agents:
  area: buses
  can: Send I2C reads, writes and write-reads by the device's own commands, or in the bus tile, which saves them.
  reach: [hub.connect, layouts.open_widget#i2c-commander, library.i2c_lists, library.i2c_list, library.save_i2c_list]
  words: [transaction, transfer, commander]
---

- Done: the tile of a bus (I2C-4) holds them: one line with the chip's address, the kind, the bytes and the length sends
  through the gate and shows the bytes read, a NACK or the bus's error. Each saved one has a name, can be changed,
  removed and put back (`sw_i2c_ui/src/line.rs`, `saved.rs`, on `sw_i2c/src/call.rs`).
- Done: the list is kept in the project, in the bus's file. The lists that older versions kept by role and bus path in
  `<data>/library/i2c/` show below it and can be brought into the project; `library.i2c_list`, `i2c_lists` and
  `save_i2c_list` still read and write them (`on_pc.rs`, `sw_library/src/library.rs`, `sw_i2c/src/shelf.rs`). The web
  build has no files and answers these unavailable.
- Done: every change of the project's list is kept at once, without a Save: at most 64 transactions for each bus, with a
  name where the person gave one, in `files/i2c/<role>/<bus>.toml`. "Save this one" adds what the line holds, "Keep on
  this PC" keeps one for every project in `<data>/library/i2c/`, and Undo remove takes a removal back.
- Done: the line takes every 7-bit address, the reserved ones too, and a 10-bit one, written with three digits, where the
  bus can send it.
- Done: the widget's kind is still `i2c-commander`, so saved layouts open the tile.
