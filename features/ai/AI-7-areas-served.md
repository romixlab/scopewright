---
id: AI-7
title: Areas served
status: wip
summary: "`sw_commands` serves `session`, `capture`, `hub`, `view`, `layouts` and `library` through the domain crates."
code:
  - crates/commands/sw_commands/src/view.rs
  - crates/commands/sw_commands/src/capture.rs
  - crates/domain/sw_track_reads/src
  - crates/domain/sw_recording/src/sources
related: [DEC-1, PLAT-12]
agents:
  inside: which areas of the command API are served
---

- Done: `view`, `layouts` and `hub` (`sw_commands/src/view.rs`, `sw_layout_commands/src/layouts/mod.rs`, `sw_recording/src/hub.rs`).
- Done: `session` lists the one session, its tapes and its jobs, renames and removes tapes (`session.rs`).
  `capture` records, gives the recording state, stops a recording and reads tracks (`capture.rs`, `record.rs`,
  `read/`).
- Done: `session` opens and saves projects, edits and lists their comments and markers, and takes edits back
  (`project.rs`, `edits.rs`).
- Done: `session.sources.list` lists the streams of every device under a role (`sources.rs`).
  `session.sources.missing` names what that list lacks and why: a device that is not connected or sends nothing, a
  part that did not answer, a part whose definition the app does not have (`sources/missing.rs`).
- Missing: commands that wait for their feature answer `unimplemented` and name it in a `TODO`: those of
  decoders wait for DEC-1.
- Missing: `library` waits for the decoder contract and a register-map model (PLAT-12).
