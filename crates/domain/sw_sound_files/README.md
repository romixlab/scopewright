# sw_sound_files

Sound files opened from any source of bytes, whatever their format: one head, one kind of block, and what was left out
(FILE-22).

Layer `domain`, builds for wasm32. `SoundFile::open` picks the reader by the file's first bytes. It opens no path,
starts no thread and knows no track; `sw_sound` writes the samples onto one.

| Files | Codecs |
|---|---|
| WAV, RF64, Wave64 | integers, floats, A-law and µ-law |
| AIFF, AIFF-C, CAF | the same; in CAF also AAC-LC and Apple Lossless |
| MP4, M4A | AAC-LC and Apple Lossless, not in fragments |
| MP3 | layer III |
| FLAC | FLAC |
| Ogg | Opus and Vorbis, through `sw_ogg` |

`SoundFile::open_raw` reads samples without a header as the caller lays them out.

- The silence an encoder adds is cut where the file says how much it is. `missing` says so where it does not.
- What does not decode is counted and left out: the index of the next block jumps, so later sound keeps its time.
- A step (`open`, `next_block`) reads and decodes a bounded amount, also over junk. A block may be empty then.
- Any other codec is an error that names it. Of several sounds the first is read, and `damage` tells of the others.

The containers are read here, for symphonia's readers scan without a limit and leave out edit lists. Its decoders of
MP3, AAC and Apple Lossless are used. The fuzz target is `sound_files`.
