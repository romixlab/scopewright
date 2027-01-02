---
id: FILE-6
title: Sound file metadata
status: done
summary: A sound track keeps what its file said of itself, and its info shows the track as a sound, not a bare series.
code:
  - crates/formats/sw_sound_files/src/source.rs
  - crates/commands/sw_sound_commands/src/reading.rs
  - crates/ui/sw_timeline_ui/src/notes.rs
tests:
  - crates/tests/sw_commands_tests/tests/it/sound.rs
  - crates/ui/sw_timeline_ui/tests/it/sound.rs
related: [TL-249]
agents:
  inside: what the info of a sound track says of its file
---

- Done: reading a sound file keeps its rate, channels, sample format, bits a sample, length, container, codec and
  tags (title, date, originator and the like from INFO, bext or Vorbis comments, eventfull TL-249) as a
  `sw_items::sound::SoundSource` (w1.8), the application item of the file run's record, so a saved project keeps it
  (`sw_sound_files/src/source.rs`, `sw_sound_commands/src/reading.rs`, `sw_capture` `begin_holding`).
- Done: the lane's card and info window name the track `sound · WAV · 48 kHz · 24-bit · 2 channels`, with File
  and Tags rows (eventfull TL-250, `sw_timeline_ui/src/notes.rs`). Tests: `sw_commands_tests/tests/it/sound.rs`,
  `sw_timeline_ui/tests/it/sound.rs`.
