---
id: CAN-8
title: CAN logs read back
status: done
summary: Logs of other programs come in as frame tracks, a bus each. The formats are candump, Vector ASC and pcapng.
code:
  - crates/domain/sw_can/src/log.rs
  - crates/domain/sw_can/src/log
  - crates/domain/sw_readers/src/can_log.rs
  - crates/commands/sw_sound_commands/src/items_file.rs
  - crates/product/scopewright/src/dbc.rs
tests:
  - crates/domain/sw_can/tests/it
  - crates/domain/sw_readers/tests/it/can_log.rs
  - crates/tests/sw_commands_tests/tests/it/can_logs.rs
related: [CAN-2, CAN-3]
agents:
  area: can
  can: Open a candump, Vector ASC or pcapng log as a track of frames for each bus.
  reach: [session.tapes.open_file]
  words: [import, load]
---

- `candump -l`, Vector's ASC and captures of link type 227 open as a track of frames for each bus, which a DBC file takes.
- An error frame is an item of the bus's errors or of its controller's states. Lost frames are told, not counted.
- A line with a mistake costs that line alone: 20 are told by number, the rest are counted.
- An ASC date names no zone, so such a log starts now, undated.
- A DBC file picked or dropped together with a log is offered for each of its buses (CAN-6).
- File, Import, a drop on the timeline and `session.tapes.open_file` open them. On the Data page an `.asc` is a table.
