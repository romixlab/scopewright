---
id: FILE-22
title: More sound formats
status: testing
summary: MP3, M4A and MP4, AIFF, CAF, Wave64 and RF64 files open as WAV and FLAC files do, read in pure Rust.
code:
  - crates/domain/sw_sound_files/src
  - crates/domain/sw_sound/src/write.rs
  - crates/domain/sw_commands/src/file.rs
  - crates/ui/sw_session_ui/src/open
tests:
  - crates/domain/sw_sound_files/tests/it
  - crates/domain/sw_sound/tests/it/files.rs
  - crates/tests/sw_commands_tests/tests/it/sound_files.rs
  - crates/tests/sw_sound_testkit/src/files.rs
  - fuzz/fuzz_targets/sound_files.rs
related: [FILE-2, FILE-3, FILE-6]
---

- Done: `.mp3`, `.m4a`, `.mp4`, `.aif`, `.aiff`, `.aifc`, `.caf`, `.w64` and `.rf64` open by the Open button, Import, a
  drop and `session.tapes.open_file`. In MP4 the codec is AAC-LC or Apple Lossless; CAF holds these and plain samples.
- Done: the silence an encoder adds is cut, by the LAME header of an MP3 file and the edit list or `iTunSMPB` of an MP4
  file. An MP3 file that does not say how much it is opens whole, and the notice says so.
- Done: of a film or of several sounds the first sound is read, and the notice says what is left out.
- Done: a part that does not decode becomes silence of its length and is counted. A cut file gives its good part. This
  holds for WAV and FLAC too.
- Done: an RF64 file takes its length from the `ds64` chunk, also past 4 GiB.
- Done: opening a file and reading a block are bounded in bytes and in packets, so a reader never works for long
  without answering.
- Done: `SoundFile::open_raw` reads samples without a header, by the rate, channels, number type and byte order given.
- Next: a window that asks for the layout of raw samples.
- Not read: HE-AAC, AAC of more than two channels, AC-3, protected files, MP4 in fragments, and MP3 or plain samples in
  MP4. The error names the codec.
- An Apple Lossless file whose table of packets stands after the sound is refused when it is cut, for nothing tells
  where a packet starts.
