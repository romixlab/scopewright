# sw_ogg

Sound in Ogg files (`.ogg`, `.oga`, `.opus`), Opus and Vorbis, read in pure Rust (FILE-2). It opens no file: a caller gives it anything that reads and seeks.

`OggFile::open` reads the headers and gives a `Head`: codec, rate, channels, length and tags. `next_block` gives the samples of one page after another as `f32`, the channels in the order of a WAV file. `damage` says what was left out.

- Opus comes at 48 kHz, whatever rate its recorder had. The samples of its pre-skip are left out and its output gain is applied.
- The first and the last samples of a file are cut where its positions say so.
- A page whose checksum is wrong is left out, and so is a packet that does not decode. Silence stands in the place of what is lost, so the sound after it keeps its time.
- A file cut short gives its good part.
- A source may lack bytes and say so with `WouldBlock`: `Opening::step` and `next_block` then name the bytes wanted, and the same call goes on once they are there.
- Of several sounds one after the other in one file, the first is read.

Layer `formats`, builds for wasm32. The page reader is this crate's own. `opuscule` decodes Opus and `symphonia-codec-vorbis` decodes Vorbis; neither has C or unsafe code.

Files may come from anyone. A page has at most 65,307 bytes, a packet 1 MiB. The setup header of a Vorbis stream is checked before the decoder takes it: its codebooks may take at most 32 MiB, and a setup the decoder would panic on is refused.

The fuzz target is `ogg` in the `fuzz` folder of the repository; `tests/it/corpus.rs` replays its corpus.
