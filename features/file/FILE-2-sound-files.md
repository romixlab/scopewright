---
id: FILE-2
title: Sound files
status: done
summary: A WAV or FLAC file opens as a run of tape 1 or of a tape of its own, read in pure Rust.
code:
  - crates/domain/sw_sound/src/write.rs
  - crates/domain/sw_commands/src/sound.rs
  - crates/domain/sw_session/src/file.rs
  - crates/domain/sw_sound/src/track.rs
  - crates/domain/sw_capture/src/shown.rs
  - crates/ui/sw_timeline_ui/src/play.rs
  - crates/domain/sw_track_reads/src/lib.rs
  - crates/domain/sw_commands/src/reading.rs
  - crates/domain/sw_commands/src/memory.rs
  - crates/ui/sw_session_ui/src/open
tests:
  - crates/domain/sw_sound/tests/it
  - crates/tests/sw_commands_tests/tests/it/sound.rs
  - crates/ui/sw_timeline_ui/tests/it/sound.rs
  - crates/tests/sw_commands_tests/tests/it/import.rs
  - crates/product/scopewright/tests/it/import.rs
related: [PLAT-8, AI-9]
---

A WAV or FLAC file opens as a run of tape 1, or of a tape of its own (PLAT-8), read in pure Rust: no FFmpeg, no C.

- Done: `session.tapes.open_sound` reads the file through eventfull's symphonia reader and writes its samples as the
  file stores them, 16-bit, 32-bit or float, on a series track of a new run, from the time given or now. The store
  holds them, so a saved project keeps the sound and producers run on the track (`sw_sound/src/write.rs`,
  `sw_commands/src/sound.rs`). The file is written outside the tapes' lock; a recording goes on meanwhile
  (`sw_session/src/file.rs`). An agent's path reaches as far as `agents.read_anywhere` lets it (AI-9).
- Done: such a track reads back as sound at its own rate, for the player (`sw_sound/src/track.rs`).
- Done: the closed run is put over its track, so its lane shows though no writer holds it; removing the tape
  withdraws the put (`sw_capture/src/shown.rs`).
- Done: the track draws as a waveform lane. Space plays the sound under the cursor through the sound device, the
  cursor following it, and goes on past its end (FILE-7); without a device the frame's light says so
  (`sw_timeline_ui/src/play.rs`).
- Done: the file's track lists through `capture.tracks`, so an agent gets a `TrackRef` for `find_bursts` and the
  like (`sw_sound/src/track.rs`, `sw_track_reads/src/lib.rs`).
  Tests: `sw_sound/tests/it`, `sw_commands_tests/tests/it/sound.rs`, `sw_timeline_ui/tests/it/sound.rs`.
- Done: an opened file is read as a session job outside the tapes' lock, its progress in `session.jobs.list`;
  `session.jobs.cancel` stops it between blocks and drops its run (`sw_commands/src/reading.rs`).
- Done: `session.tapes.open_file` takes `Spill`. A file whose samples take at least `session.import_spill_bytes`,
  opened into a session in RAM with a disk, answers `SpillAsked`; `First` spills the session before the samples go in,
  so RAM holds only the pieces in flight. Without a disk a file past `session.memory_max` is refused before reading
  with `NoRoom`, naming both sizes (`sw_commands/src/memory.rs`). Contract v26. Tests:
  `sw_commands_tests/tests/it/import.rs`.
- Done: the app asks on the bottom bar: Spill first, Keep in RAM or Don't open. The read shows among the bar's jobs
  with its progress; Cancel there cancels the job (`sw_session_ui/src/open`). Tests: `scopewright/tests/it/import.rs`.
