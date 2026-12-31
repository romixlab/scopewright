---
id: LOG-1
title: Device log
status: wip
summary: The lines a device logs, decoded with the table of its firmware file, live and on the timeline.
code:
  - crates/domain/sw_log/src/log.rs
  - crates/domain/sw_log/src/firmware.rs
  - crates/domain/sw_log/src/table.rs
  - crates/domain/sw_log/src/layout.rs
  - crates/domain/sw_log/src/decode.rs
  - crates/domain/sw_log/src/show.rs
  - crates/domain/sw_log/src/lines.rs
  - crates/ui/sw_log_ui/src/panel.rs
  - crates/ui/sw_log_ui/src/lines.rs
  - crates/ui/sw_log_ui/src/pick.rs
tests:
  - crates/domain/sw_log/tests/it/main.rs
  - crates/ui/sw_log_ui/tests/it/log.rs
agents:
  area: devices
  can: Read the defmt log of a device in a panel, with the ELF file of its firmware picked by hand.
  reach: [layouts.open_widget#device-log, window]
  lacks: No command reads the decoded lines, and they are not on the timeline.
  words: [firmware log, trace, ELF]
---

The Log panel follows the device's log and reads it with the ELF file the person opens. A file of another build or
encoding is refused. Until a file is open, the lines are bytes and the panel says why once. A frame the file cannot
read is shown as its bytes with the reason, and a gap says how many frames are missing. The panel keeps the last 1 000
entries and filters by level.

The frames are decoded here, not with defmt-decoder; defmt-parser reads the format strings. Each length is checked
against the bytes left. Nesting, the number of values and the length of a line have a limit. The fuzz target is
`defmt_frame`. A display hint the app does not know, `:cbor` among them, changes nothing.

Left: the lines on the timeline, finding the firmware file by its build id, and logs sent as text.
