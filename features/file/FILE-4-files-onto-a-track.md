---
id: FILE-4
title: Files onto a track
status: done
summary: A sound file goes onto an earlier file's track, so recordings of several experiments lie on one lane.
code:
  - crates/commands/sw_sound_commands/src/onto.rs
  - crates/domain/sw_session/src/file.rs
  - crates/domain/sw_capture/src/shown.rs
  - crates/domain/sw_sound/src/made.rs
  - crates/formats/sw_sound_reader/src/start.rs
  - crates/ui/sw_timeline_ui/src/onto.rs
  - crates/ui/sw_session_ui/src/open/placed.rs
  - crates/domain/sw_session/src/import.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/import_undo.rs
  - crates/tests/sw_commands_tests/tests/it/onto.rs
  - crates/tests/sw_sound_import_testkit/tests/it
  - crates/product/scopewright/tests/it/onto.rs
related: [FILE-10]
agents:
  area: sound
  can: Place a sound file on the lane of an earlier one, at its end, a time or its date.
  reach: [session.tapes.open_file_onto, session.tapes.onto_tracks, session.tapes.file_time, session.tapes.remove_file_run]
  lacks: The files need the same number of channels.
  words: [append, join, same lane]
---

A sound file goes onto the track of an earlier one, so recordings of several experiments lie on one lane: after its end,
at a time, or at the time the file says it was made. A new track stays a choice.

- Done: `session.tapes.open_file_onto(path, track, start, spill)` joins the track's tape and writes under the earlier
  file's name, so the run lands on that track; it is shown over its own span, the runs below showing around it.
  `Append` starts where the last run on the track ends, `At` at a time, `FileTime` where the file says. Another
  channel count is refused with `OtherChannels`. Another sample type widens the track to hold both (FILE-10). Every
  file run keeps its file's name, saved with its tape (sw_items w1.7), which names its track
  (`sw_sound_commands/src/onto.rs`, `sw_session/src/file.rs`, `sw_capture/src/shown.rs`).
- Done: `session.tapes.file_time(path)` says when a file was made and from where: a Broadcast WAV `bext` chunk, a RIFF
  LIST INFO `ICRD`, a FLAC Vorbis comment `DATE`, else the file's modified time, which may be wrong
  (`sw_sound_reader/src/start.rs`, `sw_sound/src/made.rs`).
- Done: `session.tapes.remove_file_run(run)` takes a file's run off the timeline, so a placed file can be placed again.
  Undo brings it back, so its bytes stay in the project file. Contract v33. Tests: `sw_commands_tests/tests/it/onto.rs`, `sw_sound_import_testkit/tests/it`.
- Done: a file dragged over a sound lane shows its zones: the lane's body places it at the time under the pointer,
  which a line names; at the lane's end Append, At file time (the time read, with its source and "may be wrong"
  for a modified time) and New track, each with a tooltip (`sw_timeline_ui/src/onto.rs`).
- Done: the bottom bar's Placed choice moves the last drop's files to another of the four places, or Keep ends it;
  off with the reason while a file is still read (`sw_session_ui/src/open/placed.rs`).
- Done: a lane holding several files' runs names them in its source badge and opener (eventfull TL-241,
  `Commands::file_of`). Tests: `scopewright/tests/it/onto.rs`, snapshot `onto_zones`.
