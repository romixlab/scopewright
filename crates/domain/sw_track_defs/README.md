# sw_track_defs

Definitions of tracks that a capture adds.

- `TRACK_KEY_ROOT`: the namespace of the keys of this app's own tracks.
- `BankTrack`: a bank of digital signals, one track that holds the changes of many signals (LA-4); `BankSignalShape` is one of
  them, with its scope, name, width and levels.
- `rows_of`: how many rows one lane needs for a bank, up to `BANK_ROWS_MAX`.

Layer `domain`. `sw_capture` adds these tracks to a run.
