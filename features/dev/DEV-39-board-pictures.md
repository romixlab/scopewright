---
id: DEV-39
title: Board pictures from KiCad
status: wip
summary: A picture of any board from its KiCad file, each pin in the colour of what it carries.
code:
  - crates/foundation/sw_pcb
  - crates/ui/sw_pcb_ui
  - crates/contracts/sw_library_api/src/boards.rs
  - crates/commands/sw_library/src/boards.rs
  - crates/domain/sw_portwright/src/board.rs
  - crates/ui/sw_portwright_ui/src/board.rs
tests:
  - crates/foundation/sw_pcb/tests/it
  - crates/ui/sw_pcb_ui/tests/it
  - crates/tests/sw_commands_tests/tests/it/boards.rs
related: [DEV-2, PWR-3]
agents:
  area: devices
  can: Look up the pins of a circuit board by its KiCad picture, with net and what each carries.
  reach: [library.boards, library.board, library.board_pins]
  lacks: Only the panels of a Portwright draw a board.
  words: [pinout, connector, PCB, schematic]
---

A board is two files. `NAME.board.toml` is the snapshot that `vz board pull` writes from the KiCad file; nobody edits it.
`NAME.picture.toml` is written by hand: from which side the board is seen, how it is turned, which parts stand out, and
what each net or pin is called, carries and depends on. The crate docs of `sw_pcb` show every key.

- A connector has the outline and the line work of the snapshot, and a plain box where the snapshot has none. Any part
  may have pads.
- A part on a mounting hole is not drawn as a box; the hole is.
- A pin takes its name from its own entry, from that of its net, or from the net's own name. It has the colour of what it
  carries while the property it depends on is on, and the colour of trouble after a fault.
- A name that the board does not have is refused with its line, so a board that changed under its picture is noticed.
- A board of a project lies in its `files/boards/`; the app has that of the Portwright dongle, `b153b`. Of two with one
  name the project's counts. `library.boards`, `library.board` and `library.board_pins` tell of both.
- Both files count as untrusted: they have limits, and the fuzz target is `board`.

The Pins and Device panels draw the Portwright dongle from these files, its chips with their pads and line work. A pad
of a chip lights with its net, as the contact of a connector does.

Left: a tile that draws a project's board for any device, and names on the pins of a chip in the picture.
