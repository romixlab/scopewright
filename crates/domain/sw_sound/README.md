# sw_sound

Sound files (WAV, FLAC, Ogg) read in pure Rust onto a series track of a tape, and such a track read back as sound to
play (FILE-2).

Layer `domain`, builds for wasm32. `write` reads a file through `eventfull_symphonia` and writes its samples as
stored, 16-bit, 32-bit or float, on a series track of a capture: the session's store keeps them, so producers such as
a spectrogram run on the track and a project holds it without the file. `sw_ogg` reads the Opus and Vorbis
of an Ogg file, as floats; `SoundFile` picks the reader by the file's first bytes and says what of a damaged file is
left out. `TrackSound` reads such a track back as an `eventfull_sound::SoundRead` at its own rate, which the player takes through `eventfull_symphonia::Reshape`.

`TimelineMix` adds up all lanes of a project (FILE-19): a thread per lane reads and resamples, a slow lane is silent and
says so, and a limiter turns down softly what goes past full scale. `Choice` says which tracks are muted or soloed.

No native code: symphonia, opuscule and rubato are pure Rust, so the app takes no FFmpeg for sound.
