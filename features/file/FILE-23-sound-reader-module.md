---
id: FILE-23
title: Sound files as a module of readers
status: wip
summary: Sound files of every format, and raw samples, are read by a module behind the reader contract, as recordings.
code:
  - crates/formats/sw_sound_reader/src
  - crates/formats/sw_sound_files/src/told.rs
  - crates/formats/sw_sound_files/src/written.rs
  - crates/formats/sw_sound_files/src/source.rs
  - crates/formats/sw_sound_files/src/said.rs
  - crates/domain/sw_sound/src/import
  - crates/domain/sw_data/src/import/recordings.rs
  - crates/domain/sw_data/src/import/in_turns.rs
  - crates/domain/sw_session_host/src/page.rs
  - crates/ui/sw_import_ui/src/window/file/sound.rs
tests:
  - crates/formats/sw_sound_reader/tests/it
  - crates/formats/sw_sound_files/tests/it/fuzzed.rs
  - crates/product/sw_worker/tests/it/sounds.rs
  - crates/tests/sw_commands_tests/tests/it/import_undo.rs
  - crates/product/scopewright/tests/it/data_import.rs
related: [FILE-2, FILE-4, FILE-6, FILE-13, FILE-22, DATA-15]
agents:
  area: sound
  can: Take a file of bare samples in as a track, by its rate, channels and kind of number.
  reach: [data.import, window]
  words: [raw, PCM, headerless, binary]
---

- Done: `sw_sound_reader::module` is a module with two readers, and `add` puts them into the app's own module of readers.
- Done: the app takes every sound file in through it: opened, dropped, imported, onto a track, by a script and by an agent.
  The readers run in the worker's program, so the app's process parses no sound file from outside.
- Done: the samples come over a feed, straight into the run on the disk. The memory of the app does not grow with the file.
- Done: the reader `sound` tells a file by its first bytes and says how: "The file begins as WAV files do: 48 kHz ·
  24-bit · 2 channels." An ending alone makes no sound. An MP4 file whose table of packets stands at its end is only
  perhaps a sound, for its first bytes may be those of a film without one.
- Done: the reader `sound-raw` takes `.raw` and `.pcm`, by the ending only, and reads the samples by its settings: rate,
  channels, kind of number, byte order.
- Done: a file is one recording with one track of all channels, defined as a session defines it, on a clock at the rate
  of the file. It states its length, or about how long it is.
- Done: a start with a zone is a moment in UTC. One without a zone is a date and a time of day, and no zone is guessed. A
  day without a time is placed at midnight, and a note says that this is doubtful.
- Done: what the file says of itself goes with the recording as `SoundSource` (FILE-6). Tags past 64 KiB are left out and
  named.
- Done: a damaged part is a gap, so later sound keeps its time, and the places are named. A file cut short gives its good
  part and says how much of it is there. A film's picture and further sounds are named. An encoder's silence that is still
  there is a note.
- Done: the reader asks for bytes in blocks of 256 KiB and keeps the last four. It starts no thread and never holds the
  whole file.
- Not read: more than 2^32 samples, and samples past the length a file states. Both are said.
- Done: a `.raw` or `.pcm` file picked as a data file shows the settings of `sound-raw` in the import window, with the
  length, rate, channels and kind of number they lead to. "Add the sound" puts it on a track of the gathering tape.
- Done: on the web the readers run in the page, in turns of about 4 ms: the page draws and hears a stop in between. A turn
  follows once the page has handled its messages (`sw_session_host/src/page.rs`).
