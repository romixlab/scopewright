---
id: CAN-6
title: Signals by a DBC file
status: wip
summary: A DBC file of the project turns the frames of a bus into messages and signals, chosen ones as curves and lanes.
code:
  - crates/foundation/sw_dbc
  - crates/decoders/sw_decode_dbc
  - crates/contracts/sw_can_items
  - crates/domain/sw_can/src/signals.rs
  - crates/commands/sw_commands/src/decoders/dbc.rs
  - crates/commands/sw_commands/src/decoders/can_open.rs
  - crates/domain/sw_attach/src/decoding/shared.rs
  - crates/domain/sw_decode/src/left.rs
  - crates/ui/sw_can_ui/src/signals.rs
  - crates/ui/sw_can_ui/src/signals
  - crates/ui/sw_can_ui/src/recorded.rs
  - crates/domain/sw_jobs/src/can.rs
  - crates/ui/sw_timeline_ui/src/dbc_onto.rs
  - crates/product/scopewright/src/dbc.rs
tests:
  - crates/foundation/sw_dbc/tests/it
  - crates/decoders/sw_decode_dbc/tests/it
  - crates/tests/sw_commands_tests/tests/it/can.rs
  - crates/tests/sw_commands_tests/tests/it/can_project.rs
  - crates/ui/sw_can_ui/tests/it/recorded.rs
  - crates/product/scopewright/tests/it/dbc.rs
related: [CAN-2, DEC-1, TL-380]
agents:
  area: can
  can: Turn frames into messages and signals by a DBC file, chosen signals as lanes.
  reach: [session.can.dbc, session.can.attach_dbc]
  words: [J1939, decode, speed]
---

- Intel and Motorola order, signed and unsigned numbers, factor, offset, unit, limits, named values and plain
  multiplexing are read, for 11-bit and 29-bit identifiers and CAN FD lengths.
- A statement with a mistake is left out and told with its line; the rest of the file is read.
- An identifier above 0x7FF without the mark of 29 bits is read as one of 29 bits, noted once for the file.
- A second signal of a name with other bits is `Name#2`; one past the end of its message is kept for a longer frame.
- Units are known in the words files use, `meters/sec` or `Unit_PerCent`. `C` is °C only where the signal's name or comment
  says that it is a temperature; what may be two units, as `g` or `NM`, stays text.
- A signal keeps its raw number beside the scaled value. A unit that is not known stays text.
- A chosen signal has a lane whose value holds until it changes. Lost frames leave it unknown until the next one.
- `session.can.dbc` tells what a file of the project holds; `session.can.attach_dbc` puts its signals on the timeline.
- Selectors under selectors (`SG_MUL_VAL_`), floats (`SIG_VALTYPE_`), comments, cycle times (`GenMsgCycleTime`) and value
  tables are read, wherever they stand in the file.
- A lane is unknown from three cycles after the last frame of its message, where the file tells a cycle, and where a float
  is no number. On a silent bus the old value stands until the next frame or the end.
- In the panel a DBC file is chosen from the project or brought in; its mistakes show with their lines, and ticked signals
  get lanes.
- "Signals of a DBC file…" in the menu of a lane of CAN frames opens the panel on that track, also of a log without a device.
  What is chosen there is kept in the project for the bus of a log of that name.
- A DBC file dropped on such a lane is brought into the project and opens there. One dropped or picked together with a log is
  offered for its buses on the bottom bar. Any other goes into the project, and a notice says where it is used.
- The list of signals begins with the messages that have frames, counts them, and finds by name, message or identifier.
- A bus whose file in the project names a DBC file gets its lanes by itself when its frames begin to be recorded. Lanes
  taken away stay away until the next recording. A missing or broken file is told once, and the frames record without it.
- A file attached again to the same bus changes the decoder there: other lanes, or what the file says now. Signals saved
  with the project give way, recording by recording, to the same ones once they are decoded again to the end. Those whose
  frames are gone, or whose decoding failed or was cancelled, stay.
- A frame that came late to a recorded bus stands in its place in the panel. One before the frames already read has the panel
  read the recording again; the old table stays until that is done.
