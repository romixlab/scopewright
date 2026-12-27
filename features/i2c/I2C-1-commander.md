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
  - crates/domain/sw_commands/src/library.rs
  - crates/domain/sw_i2c/src/shelf.rs
tests:
  - crates/ui/sw_i2c_ui/tests/it/line.rs
related: [I2C-4]
---

- Done: the tile of a bus (I2C-4) holds them: one line with the chip's address, the kind, the bytes and the length sends
  through the gate and shows the bytes read, a NACK or the bus's error. Each saved one has a name, can be changed,
  removed and put back (`sw_i2c_ui/src/line.rs`, `saved.rs`, on `sw_i2c/src/call.rs`).
- Done: the list is kept in the project, in the bus's file. The lists that older versions kept by role and bus path in
  `<data>/library/i2c/` show below it and can be brought into the project; `library.i2c_list`, `i2c_lists` and
  `save_i2c_list` still read and write them (`on_pc.rs`, `sw_commands/src/library.rs`, `sw_i2c/src/shelf.rs`). The web
  build has no files and answers these unavailable.
- Done: the widget's kind is still `i2c-commander`, so saved layouts open the tile.
