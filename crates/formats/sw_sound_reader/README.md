# sw_sound_reader

The readers of sound files as a module behind the reader contract of eventfull (FILE-23).

Layer `formats`, builds for wasm32. `module` gives the module `tech.vhrd.scopewright-readers.sound` alone, `add` puts its readers and settings into another module.

| Reader | Takes a file by |
|---|---|
| `sound` | its first bytes: WAV, RF64, Wave64, FLAC, Ogg, MP3, MP4, AIFF, CAF |
| `sound-raw` | its ending, `.raw` or `.pcm`: samples without a header, read by the settings |

A file is one recording with one track of all channels, on a clock that runs at the rate of the file. What the file says of itself goes with it as the item `SoundSource` of `sw_items`.

- A start is a moment where the file names a zone, else a date and a time of day. No zone is guessed.
- Damaged parts are gaps, so later sound keeps its time. A file cut short gives what is there. Both are named.
- A reader opens no file and starts no thread. It keeps the last four blocks of 256 KiB it asked for; the tables of a format have the limits of `sw_sound_files`.

All parsing is in `sw_sound_files`, whose fuzz target `sound_files` covers it, so this crate has no fuzz target. The tests drive the module over a carrier in memory and compare the samples with those `SoundFile` gives.
