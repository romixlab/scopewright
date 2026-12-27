# Tracks of your own

A script puts its values on the timeline. Its tracks behave like recorded ones: lanes, views, analyses, exports. Topic
`scripts`: checking and following a run. A track's `kind`:

- `Series`: samples at a fixed pace, in `sampled`. XY view, spectrum and spectrogram need one.
- `Points`: values at times of their own. `State`: each holds until the next. `Spans`: each item has an `end`.

1. A program makes two series and an event track. SCRIPT is the answer.

```json
{"tool":"execute","arguments":{"path":"scripts.create","args":{"script":{"name":"tones","used_as":"Program","text":"// scopewright 47\n// Makes two tones, half a second at 8 kHz, and marks their middle.\nlet start = now();\nlet pace = #{ start: start, period: q(\"8 kHz\"), channels: 1 };\nlet made = capture.create_tracks(#{ tracks: [\n    #{ name: \"x\", kind: \"Series\", unit: \"V\", sampled: pace },\n    #{ name: \"y\", kind: \"Series\", unit: \"V\", sampled: pace },\n    #{ name: \"marks\", kind: \"Points\", unit: \"\" },\n] });\nlet x = []; let y = [];\nfor n in 0..4000 {\n    let turn = 0.05 * n;\n    x.push(sin(turn)); y.push(cos(turn));\n}\ncapture.append_samples(made[0], x, ());\ncapture.append_samples(made[1], y, ());\ncapture.append(made[2], [#{ at: start + q(\"250 ms\"), end: (), value: #{ Text: \"middle\" } }]);\n"}}}}
```

```json
{"tool":"query","arguments":{"path":"scripts.check","args":{"script":"SCRIPT"}}}
```

```json
{"tool":"execute","arguments":{"path":"scripts.run","args":{"spec":{"script":"SCRIPT","revision":"REVISION","on":"Session","seen":null}}}}
```

2. Wait for its end, then find what it made. SERIES is its series `x`.

```json
{"tool":"follow","arguments":{"path":"scripts.follow","args":{"run":"RUN"},"limit":100,"wait_ms":5000}}
```

```json
{"tool":"query","arguments":{"path":"capture.tracks","args":{"filter":{"name":"x"},"limit":100}}}
```

- `now()` is the session's time. `append` takes up to 1,024 items a call, `append_samples` up to 16,384 numbers:
  fill in blocks. Both go in order of time.
- `period` is a time, `q("125 us")`, or a rate. `at` in place of the last `()` leaves a gap in a series.
- `capture.create_block_tracks` makes tracks for much data: `Levels` of digital lines for `append_levels`, a byte a
  sample; `Numbers` in single precision for `append_samples`; `CanFrames` for `append_frames`. In a script `noise`,
  `random`, `pulse_width` and `low_pass` make a block at once.
- The script's end ends the run of its tracks. Without a script, `capture.finish` does: its `run` names the tape
  in `session.tapes.list` and the run.
- `capture.save_span` copies a range of time with its tracks to a named tape.
- `session.tapes.on_no_tape` lists what a crash left; `session.tapes.adopt` puts one on a tape.
- `capture.fields` names the fields a filter, a rate and a heat map of a track take.

3. An analysis is a script with `fn analyse(input, settings)`. It reads one series and calls no commands. In it
   `input.mean(from, to)`, `min`, `max` and `edges(from, to, level)` read; `track(name, unit)` makes a series to `put`
   values on, `track(name)` one for `item(from, to, title, #{ .. })`. `fn settings()` gives defaults.

```json
{"tool":"execute","arguments":{"path":"scripts.create","args":{"script":{"name":"means","used_as":"Analysis","text":"// scopewright 47\n// The mean of each 100 ms.\nfn analyse(input, settings) {\n    let means = track(\"mean\", input.unit);\n    if input.start == () { return; }\n    let from = input.start;\n    while from < input.end {\n        let to = from + q(\"100 ms\");\n        try { means.put(from, input.mean(from, to)); } catch { }\n        from = to;\n    }\n}\n"}}}}
```

```json
{"tool":"execute","arguments":{"path":"session.analyses.start","args":{"track":"SERIES","settings":{"Script":{"script":"SCRIPT","settings":""}}}}}
```

4. A decoder is a script with `fn feed(chunk, out)`. It gets each UART chunk, `chunk.data`, keeps its state in
   `this`, and calls `out.put(first, last, title, #{ .. })`. `session.sources.attach_decoder` starts it.

5. A look is a script with `fn show(item)`: how a track's items show. `session.looks.choose` gives it the
   track, `session.looks.list` tells its error. Topic `scripts` has an example.
