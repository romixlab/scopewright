# sw_logic

Logic analyzers: what one is asked for and what fits it, its data as levels, and a capture as digital lanes.

Layer `domain`, builds for wasm32, no egui, no device calls: those are in `sw_logic_commands`.

- `port` finds the items of `ww_logic_analyzer` in a device's API (LA-1).
- `check` says why a capture does not fit an analyzer, or a lane: at most `LEVELS_MAX` levels.
- `raw::levels` and `Toggles` turn a raw chunk and the transitions of the channels into levels. Both check everything the
  device says, and never go on where a chunk brings nothing new.
- `trigger::told` puts a trigger into words.
- `rate::exact` is a rate as a ratio, so that sample `k` lies at the first one plus `k` divided by the rate.
- `TakeWriter` writes a capture as a run: one bank of signals with a wire for each channel, and the track of its marks.
- `MarkDescriber` tells a mark as text.

The fuzz target `logic_chunks` reads any bytes as chunks; its corpus is replayed by the tests.
