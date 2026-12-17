# sw_sound

Sound files (WAV, FLAC) read in pure Rust onto a series track of a tape, and such a track read back as sound to play
(FILE-2).

Layer `domain`, builds for wasm32. `write` reads a file through `eventfull_symphonia` and writes its samples as
stored, 16-bit, 32-bit or float, on a series track of a capture: the session's store keeps them, so producers such as
a spectrogram run on the track and a project holds it without the file. `TrackSound` reads such a track back as an
`eventfull_sound::SoundRead` at its own rate, which the player takes through `eventfull_symphonia::Reshape`.

No native code: symphonia and rubato are pure Rust, so the app takes no FFmpeg for sound.
