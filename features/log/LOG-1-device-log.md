---
id: LOG-1
title: Device log
status: wip
summary: The lines a device logs, decoded with the table of its firmware file, live and on the timeline.
code:
  - crates/domain/sw_log/src/log.rs
  - crates/domain/sw_log/src/firmware.rs
  - crates/domain/sw_log/src/lines.rs
  - crates/ui/sw_log_ui/src/panel.rs
  - crates/ui/sw_log_ui/src/lines.rs
  - crates/ui/sw_log_ui/src/pick.rs
tests:
  - crates/ui/sw_log_ui/tests/it/log.rs
---

The Log panel follows the device's log and reads it with the ELF file the person opens. A file of another build or
encoding is refused. Until a file is open, the lines are bytes and the panel says why once. A frame the file cannot
read is shown as its bytes with the reason, and a gap says how many frames are missing. The panel keeps the last 1 000
entries and filters by level.
A frame that may hold a list of formats (`{=[?]}`) is never decoded: the decoder makes room by the length the frame gives.
Left: the lines on the timeline, finding the firmware file by its build id, and logs sent as text.
