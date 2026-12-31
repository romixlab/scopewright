---
id: DEC-12
title: Decoders kept in the project
status: wip
summary: A project keeps its attached decoders with settings and inputs, and attaches them again when it is opened.
code:
  - crates/contracts/sw_items/src/attached_decoder.rs
  - crates/domain/sw_session/src/decoders_kept.rs
  - crates/domain/sw_attach/src/again.rs
  - crates/domain/sw_attach/src/kept.rs
  - crates/domain/sw_attach/src/absent.rs
  - crates/domain/sw_attach/src/decoding/taken_over.rs
  - crates/domain/sw_decode/src/saved.rs
  - crates/domain/sw_commands/src/session/decoders.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/decoders_kept.rs
related: [DEC-1, DEC-6, DEC-11, CAN-6, SCR-1]
agents:
  area: analyse
  can: Find the decoders of an opened project attached as they were, and take a detach back.
  reach: [session.sources.list, session.sources.detach_decoder, session.history.undo]
  lacks: Decoders that the file of a CAN bus attaches by itself come back with the next recording, not on opening.
  words: [saved, reopen]
---

- Kept are the decoder, its settings, its inputs and lines, and the place of a DBC file in the project. A file outside the
  project is never named or read.
- A chain comes back in order, each decoder under its number.
- Opening decodes nothing: the saved outputs are taken over. A new recording goes through the decoders.
- Attaching and detaching are edits: undo takes them back. A decoder that comes back by an undo decodes again.
- A script that waits for its first Run stands as attached but off, and a failed job says why. Nothing in the project can
  say that it was allowed: that is known on the PC alone.
- A decoder that this app lacks, or whose settings or file do not fit, stands as off with its reason.
- A decoder whose source is gone stays listed with its reason.
- Damaged entries, circles, a number used twice and all past 32 decoders are left out. A notice names them, and they stay
  in the project.
- An older version of the app skips the entries and opens the rest.
