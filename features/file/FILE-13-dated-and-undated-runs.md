---
id: FILE-13
title: Dated and undated runs
status: wip
summary: A run is dated, by its file or its device, or undated.
code:
  - crates/domain/sw_sound/src/made.rs
  - crates/formats/sw_sound_reader/src/start.rs
  - crates/commands/sw_sound_commands/src/onto.rs
  - crates/ui/sw_timeline_ui/src/onto.rs
  - crates/commands/sw_commands/src/session/mod.rs
  - crates/domain/sw_capture/src/files.rs
  - crates/domain/sw_session/src/file.rs
  - crates/domain/sw_session/src/far.rs
  - crates/ui/sw_linked_ui/src/linked.rs
  - crates/ui/sw_session_ui/src/open/placing.rs
  - crates/ui/sw_session_ui/src/open/far.rs
  - crates/ui/sw_session_ui/src/open/import/mod.rs
  - crates/ui/sw_session_ui/src/open/import/tests.rs
  - crates/ui/sw_timeline_ui/src/notes.rs
  - crates/ui/sw_timeline_ui/src/folds.rs
tests:
  - crates/tests/sw_sound_import_testkit/tests/it
  - crates/tests/sw_commands_tests/tests/it/onto.rs
  - crates/tests/sw_commands_tests/tests/it/record.rs
  - crates/tests/sw_commands_tests/tests/it/moves.rs
  - crates/tests/sw_commands_tests/tests/it/lanes.rs
  - crates/ui/sw_timeline_ui/tests/it/runs.rs
  - crates/ui/sw_timeline_ui/tests/it/views.rs
  - crates/product/scopewright/tests/it/dated.rs
  - crates/tests/sw_commands_tests/tests/it/files.rs
  - crates/ui/sw_timeline_ui/tests/it/folds.rs
media:
  - crates/ui/sw_timeline_ui/tests/snapshots/three_days_folded.png
related: [FILE-10]
agents:
  area: project
  can: Move opened files along the timeline as one group that keeps its distances, and find those far from the rest.
  reach: [session.tapes.move_runs, session.tapes.far_files]
  lacks: A recording of a device cannot be moved.
  words: [shift, date, offset, far, days away]
---

Zero is not a time, so an undated run never lands decades away from dated ones.

- Done: a time before 1981 is a clock nobody set (Unix or FAT zero, GPS epoch) and counts as no date, in a header
  and in a modified time alike (`sw_items::tape::DATED_FROM`, `sw_sound/src/made.rs`,
  `sw_sound_reader/src/start.rs`).
  `session.tapes.file_time` answers none for such a file, `FileTime` refuses it with `Undated`, and a drop on a
  lane shows "no date" (`sw_sound_commands/src/onto.rs`, `sw_timeline_ui/src/onto.rs`). Tests: `sw_sound_import_testkit/tests/it`,
  `sw_commands_tests/tests/it/onto.rs`. A device's run is dated by the host's clock, but not when that clock reads
  before 1981 (`sw_commands/src/session/mod.rs`; test: `sw_commands_tests/tests/it/record.rs`).
- Done: each file run counts on a clock of its own, set on UTC by an offset where the file starts; a move puts a
  new offset, so its analyses move with it, and a copy written anew (FILE-10) keeps its clock
  (`sw_capture/src/files.rs`, `sw_session/src/file.rs`). A run stands where the clock of its tracks does
  (`Captures::place_of`); a table or histogram reads a file's events onto the session's clock
  (`sw_linked_ui/src/linked.rs`). Tests: `sw_commands_tests/tests/it/moves.rs`, `lanes.rs`,
  `sw_timeline_ui/tests/it/runs.rs`, `views.rs`.
- Done: File, Import gives a file without the date its place needs no default start in a session holding a dated
  run: after the last run, at the cursor or at a typed time, a date in UTC or a session time. When the choices date a
  file in a session of undated runs, it asks whether they are anchored to a date as one group or kept apart
  (`sw_session_ui/src/open/placing.rs`, `import/mod.rs`). `SessionInfo.zero` says where time 0 stands in UTC.
  Tests: `sw_session_ui/src/open/import/tests.rs`, `placing.rs`, `scopewright/tests/it/dated.rs`.
- Done: a file run keeps what dated it: a `bext` chunk, a `LIST INFO` date, a FLAC tag or the modified time
  (`sw_items` `RunFile.dated`, w1.10; `sw_session/src/file.rs`). A time asked, now, or a move leaves it undated.
  `RunInfo.dated` says so, and a sound lane's info window has a Date row; a modified time may be wrong
  (`sw_commands/src/session/mod.rs`, `sw_timeline_ui/src/notes.rs`). Tests: `sw_session/src/file.rs`,
  `sw_commands_tests/tests/it/files.rs`, `onto.rs`.
- Done: a run keeps when its file was made, `RunInfo.own_date` and `sw_items` `RunFile.own_date` (w1.28), wherever it is
  moved, and is dated again once it stands there. The info window of a file's lane says it in the rows Date and Made
  (`sw_session/src/run.rs`, `sw_timeline_ui/src/notes.rs`).
- Done: a dated file opened into an empty project stands at its own date, which the ruler reads in UTC. A file at least a
  day from the rest, what was recorded or the file opened first, stays there too, and the bottom bar offers "Move near" and "Leave it"; it never moves by
  itself (`sw_session/src/far.rs`, `sw_session_ui/src/open/far.rs`). `session.tapes.far_files` lists such files with the
  `near` that `move_runs` takes. A move is an edit of its caller, one entry for each run, and undo takes it back.
  Tests: `sw_session/src/far.rs`, `file.rs`, `sw_commands_tests/tests/it/moves.rs`, `scopewright/tests/it/dated.rs`.
- Done: the timeline of a session holding a dated run folds the gaps of at least `session.fold_from`, 10 min by
  default; one of undated runs shows true time. The gear's choice holds until that changes
  (`sw_timeline_ui/src/folds.rs`). Test: `sw_timeline_ui/tests/it/folds.rs`.
- Done: a dated session's ruler reads UTC from the session's time 0 and shows the date at day changes; an undated
  one reads session time (`sw_timeline_ui/src/folds.rs`). Test: `sw_timeline_ui/tests/it/folds.rs`, with the
  snapshot `three_days_folded.png` of a recording a day over three days.
