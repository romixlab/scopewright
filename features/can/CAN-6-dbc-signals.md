---
id: CAN-6
title: Signals by a DBC file
status: wip
summary: A DBC file of the project turns the frames of a bus into messages and signals, chosen ones as curves and lanes.
code:
  - crates/foundation/sw_dbc
  - crates/decoders/sw_decode_dbc
  - crates/contracts/sw_items/src/can.rs
  - crates/domain/sw_can/src/signals.rs
  - crates/domain/sw_commands/src/session/dbc.rs
tests:
  - crates/foundation/sw_dbc/tests/it
  - crates/decoders/sw_decode_dbc/tests/it
  - crates/tests/sw_commands_tests/tests/it/can.rs
related: [CAN-2, DEC-1]
---

- Intel and Motorola order, signed and unsigned numbers, factor, offset, unit, limits, named values and plain
  multiplexing are read, for 11-bit and 29-bit identifiers and CAN FD lengths.
- A statement with a mistake is left out and told with its line; the rest of the file is read.
- A signal keeps its raw number beside the scaled value. A unit that is not known stays text.
- A chosen signal has a lane whose value holds until it changes. Lost frames leave it unknown until the next one.
- `session.can.dbc` tells what a file of the project holds; `session.can.attach_dbc` puts its signals on the timeline.
- Missing: extended multiplexing (`SG_MUL_VAL_`), float signals (`SIG_VALTYPE_`), comments and cycle times. A file with
  one of the first two says so.
