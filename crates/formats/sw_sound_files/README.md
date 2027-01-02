# sw_sound_files

Sound files opened from any source of bytes, whatever their format: one head, one kind of block, and what was left out
(FILE-22).

Layer `formats`, builds for wasm32. `SoundFile::open` picks the reader by the file's first bytes. It opens no path,
starts no thread and knows no track; `sw_sound` writes the samples onto one.

| Files | Codecs |
|---|---|
| WAV, RF64, Wave64 | integers, floats, A-law and µ-law |
| AIFF, AIFF-C, CAF | the same; in CAF also AAC-LC and Apple Lossless |
| MP4, M4A | AAC-LC and Apple Lossless, not in fragments |
| MP3 | layer III |
| FLAC | FLAC |
| Ogg | Opus and Vorbis, through `sw_ogg` |

`told` says of which format a file looks by its first bytes, `source` keeps what a file says of itself, and `written`
reads the times it writes in words.

`SoundFile::open_raw` reads samples without a header as the caller lays them out.

- The silence an encoder adds is cut where the file says how much it is. `missing` says so where it does not.
- What does not decode is counted and left out: the index of the next block jumps, so later sound keeps its time.
- A step (`open`, `next_block`) reads and decodes a bounded amount, also over junk. A block may be empty then.
- The bytes may arrive in pieces. A source answers a read it has no bytes for with `WouldBlock`; `Opening::step` and
  `next_block` then fail with `SoundFileError::Wanted`, which names the bytes, and go on when called again. What was
  read is kept, so a source that keeps its last four blocks of 256 KiB is enough.
- Any other codec is an error that names it. Of several sounds the first is read, and `damage` tells of the others.

The containers are read here, for symphonia's readers scan without a limit and leave out edit lists. Its decoders of
FLAC, MP3, AAC and Apple Lossless are used. The tests compare WAV and FLAC with `eventfull_symphonia`. The fuzz target
is `sound_files`.
