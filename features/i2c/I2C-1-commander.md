---
id: I2C-1
title: Commander
status: done
summary: Read, write and write-read transactions, saved per device.
code:
  - crates/domain/sw_i2c/src/call.rs
  - crates/domain/sw_commands/src/library.rs
  - crates/domain/sw_i2c/src/shelf.rs
---

- Done: the `i2c-commander` widget, the dedicated view of `ww_i2c::I2c`, holds a row per transaction of one bus:
  name, chip address, kind, bytes and length. Send calls the bus through the gate and shows the bytes read, a NACK
  or the bus's error (`sw_i2c_ui`, on `sw_i2c/src/call.rs`).
- Done: Save keeps the rows as the bus's list, by role and bus path, in `<data>/library/i2c/`, through
  `library.save_i2c_list`; `library.i2c_list` and `i2c_lists` read them back (`sw_commands/src/library.rs`,
  `sw_i2c/src/shelf.rs`). The web build has no files and answers these unavailable.
