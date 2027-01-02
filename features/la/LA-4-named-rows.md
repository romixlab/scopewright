---
id: LA-4
title: Named rows of digital lanes
status: done
summary: Each row of a captured lane bears the name of its channel, a person can rename it, and a line marks the trigger.
code:
  - crates/ui/sw_timeline_ui/src/logic_rows.rs
  - crates/ui/sw_timeline_ui/src/logic_rows/banks.rs
  - crates/ui/sw_timeline_ui/src/logic_rows/naming.rs
  - crates/domain/sw_track_defs/src/lib.rs
  - crates/commands/sw_commands/src/logic_takes.rs
  - crates/commands/sw_commands/src/session/logic.rs
  - crates/domain/sw_session/src/row_names.rs
  - crates/contracts/sw_items/src/row_name.rs
tests:
  - crates/ui/sw_timeline_ui/tests/it/logic_rows.rs
  - crates/tests/sw_commands_tests/tests/it/logic.rs
  - crates/tests/sw_commands_tests/tests/it/saved_levels.rs
related: [LA-1, LA-3]
agents:
  area: buses
  can: Rename a row of a digital lane after the signal it carries.
  reach: [session.logic.name_row]
  words: [channel name]
---

- A row is named as the capture names its channel; else as its bank names the
  signal, as that of an imported file does. Without a name it is the number of the channel.
- Captures of the same channels share a lane. It shows the names of the capture under the pointer, else of the one under
  the cursor, else of the last.
- The lane reads a series of bits and a bank of signals alike. Of a bank it shows the rows where each signal is one wire without
  a scope, 256 at most; the signals of any other bank have lanes of their own, named by the file.
- The place of the trigger shows as a line across the rows, with what the capture waited for in its tooltip.
- A row is renamed from its lane's menu, "Rename a row", or with `session.logic.name_row`. The name holds for every
  capture on the lane, stays with the project and can be undone. An empty name gives the row that of its capture again.
- eventfull asks for the names by the label of a lane alone. Where lanes of one label, as of two analyzers, name a row
  differently, that row shows the number of its channel on both.
