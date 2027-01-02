---
id: FILE-2
title: Sound files
status: done
summary: A WAV, FLAC, Opus or Ogg Vorbis file opens as a run of tape 1 or its own tape, read in pure Rust.
code:
  - crates/domain/sw_sound/src/import
  - crates/domain/sw_session/src/import.rs
  - crates/formats/sw_sound_files/src/file.rs
  - crates/formats/sw_ogg/src
  - crates/commands/sw_sound_commands/src/sound/mod.rs
  - crates/domain/sw_session/src/file.rs
  - crates/domain/sw_sound/src/track.rs
  - crates/domain/sw_capture/src/shown.rs
  - crates/ui/sw_timeline_ui/src/play.rs
  - crates/domain/sw_track_reads/src/lib.rs
  - crates/commands/sw_sound_commands/src/reading.rs
  - crates/commands/sw_commands/src/memory.rs
  - crates/ui/sw_session_ui/src/open
tests:
  - crates/tests/sw_sound_import_testkit/tests/it
  - crates/formats/sw_ogg/tests/it
  - fuzz/fuzz_targets/ogg.rs
  - crates/tests/sw_commands_tests/tests/it/sound.rs
  - crates/tests/sw_commands_tests/tests/it/ogg.rs
  - crates/ui/sw_timeline_ui/tests/it/sound.rs
  - crates/tests/sw_commands_tests/tests/it/import.rs
  - crates/tests/sw_commands_tests/tests/it/import_undo.rs
  - crates/product/scopewright/tests/it/import.rs
related: [PLAT-8, AI-9, FILE-22]
agents:
  area: sound
  can: Open a sound file as a track, such as WAV, FLAC, Ogg, Opus, MP3, M4A, AIFF, CAF or W64.
  reach: [session.tapes.open_sound, session.tapes.open_file]
  lacks: Samples of 64-bit floats are kept as 32-bit floats.
  words: [audio, Vorbis, AAC, RF64, import]
---

A WAV or FLAC file, or an Ogg file of Opus or Vorbis, opens as a run of tape 1, or of a tape of its own (PLAT-8), read in pure Rust: no FFmpeg, no C.

- Done: `session.tapes.open_sound` reads the file by the app's reader (FILE-23) and writes its samples as the file
  stores them, 16-bit, 32-bit or float, on a series track of a new run, from the time given or now. The store
  holds them, so a saved project keeps the sound and producers run on the track (`sw_sound/src/import`,
  `sw_sound_commands/src/sound/mod.rs`). The file is written outside the tapes' lock; a recording goes on meanwhile
  (`sw_session/src/import.rs`). An agent's path reaches as far as `agents.read_anywhere` lets it (AI-9).
- Done: such a track reads back as sound at its own rate, for the player (`sw_sound/src/track.rs`).
- Done: one import is one entry of the history. The run is written withheld from the timeline and is shown with its tape and
  what replaces it by one `ShowPuts`, so one undo takes all of it away and one redo brings it back. A read that is stopped,
  fails or ends with the app leaves nothing: its run is taken back at once, or when the project is opened next.
  Tests: `sw_commands_tests/tests/it/import_undo.rs`, `sw_session/src/import/tests.rs`.
- Done: the closed run is put over its track, so its lane shows though no writer holds it; removing the tape
  withdraws the put (`sw_capture/src/shown.rs`).
- Done: the track draws as a waveform lane. Space plays the sound under the cursor through the sound device, the
  cursor following it, and goes on past its end (FILE-7); without a device the frame's light says so
  (`sw_timeline_ui/src/play.rs`).
- Done: the file's track lists through `capture.tracks`, so an agent gets a `TrackRef` for `find_bursts` and the
  like (`sw_sound/src/track.rs`, `sw_track_reads/src/lib.rs`).
  Tests: `sw_sound_import_testkit/tests/it`, `sw_commands_tests/tests/it/sound.rs`, `sw_timeline_ui/tests/it/sound.rs`.
- Done: an opened file is read as a session job outside the tapes' lock, its progress in `session.jobs.list`;
  `session.jobs.cancel` stops it between blocks and drops its run (`sw_sound_commands/src/reading.rs`).
- Done: `session.tapes.open_file` takes `Spill`. A file whose samples take at least `session.import_spill_bytes`,
  opened into a session in RAM with a disk, answers `SpillAsked`; `First` spills the session before the samples go in,
  so RAM holds only the pieces in flight. Without a disk a file past `session.memory_max` is refused before reading
  with `NoRoom`, naming both sizes (`sw_commands/src/memory.rs`). Contract v26. Tests:
  `sw_commands_tests/tests/it/import.rs`.
- Done: the app asks on the bottom bar: Spill first, Keep in RAM or Don't open. The read shows among the bar's jobs
  with its progress; Cancel there cancels the job (`sw_session_ui/src/open`). Tests: `scopewright/tests/it/import.rs`.
- Done: Opus and Vorbis in Ogg files (`.ogg`, `.oga`, `.opus`) open the same way, as floats, up to 8 channels in the
  order of a WAV file. The Opus pre-skip and the padding at the end are left out and the Opus output gain is applied.
  A page with a wrong checksum is left out, with silence in its place; a cut file gives its good part. The job then
  ends in the phase `read, but ...` and the app's notice says it. Of several sounds in a row the first is read. Any
  other codec in Ogg is refused. The date of such a file is that of its last change: its `DATE` tag shows, but does not
  place it (`sw_ogg/src`, `sw_sound_files/src/file.rs`). Decoders: `opuscule` and `symphonia-codec-vorbis`, without C and
  unsafe code. The setup of a Vorbis stream is checked first, for the decoder panics on a few that no encoder writes
  (`sw_ogg/src/setup.rs`). Tests: `sw_ogg/tests/it`, the fuzz target `ogg`, `sw_commands_tests/tests/it/ogg.rs`,
  `scopewright/tests/it/open.rs`.
