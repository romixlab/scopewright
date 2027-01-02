# Record

A word in capitals stands for a value of an earlier answer. Recording needs no approval.

1. What can be recorded. Take a source with `"live":true` and `"blocked":null`. A `Meter` gives a series, a `Port`
   events.

```json
{"tool":"query","arguments":{"path":"session.sources.list"}}
```

   A device or a part of it that is not in the list is in this one, with the reason:

```json
{"tool":"query","arguments":{"path":"session.sources.missing"}}
```

2. What an input is, and its level before a recording: state, scale, rates, bits. `reading` opens the input, listens for
   `over` and closes it. One that another program uses answers `InUse`.

```json
{"tool":"query","arguments":{"path":"session.inputs.list"}}
```

```json
{"tool":"execute","arguments":{"path":"session.inputs.reading","args":{"source":{"role":"pw0","path":"plug.current"},"over":"500 ms"}}}
```

3. Start. `"Gathering"` puts the run on the tape everything goes to; `{"Own":{"name":"boot"}}` on a tape of its own.
   Without `sources` it records what the person has chosen in the app. While a run records, another call adds its sources.
   The answer has the `tape`, the `run` and `refused`: the sources that did not open, each with `why`. The others record.
   It is the error `NoneOpened` when none opens. `NotOnDevice` lasts until the device is connected again.

```json
{"tool":"execute","arguments":{"path":"capture.record","args":{"spec":{"sources":[{"role":"pw0","path":"console[0].received"},{"role":"pw0","path":"plug.current"}],"onto":{"Own":{"name":"boot"}}}}}}
```

4. Whether it records, and what.

```json
{"tool":"batch","arguments":{"calls":[{"path":"capture.state"},{"path":"capture.recorded"}]}}
```

   How far each source is behind what the app draws, and in which part of the way. `grows` says that the PC does not keep
   up. `track` is a source of its own: record it to keep the delay beside the recording. It ends with its source.

```json
{"tool":"query","arguments":{"path":"session.sources.delays"}}
```

5. Wait for something while it runs. `capture.live` says how tracks grow; the tracks can be read meanwhile.

```json
{"tool":"query","arguments":{"path":"capture.tracks","args":{"filter":{},"limit":100}}}
```

```json
{"tool":"follow","arguments":{"path":"capture.live","args":{"tracks":["TRACK"],"every":"500 ms"},"limit":3,"wait_ms":5000}}
```

```json
{"tool":"query","arguments":{"path":"capture.items","args":{"query":{"track":"TRACK","range":{"start":"0 s","end":"3600 s"},"filter":{"types":[],"text":"ready"},"limit":1,"detail":"Line"}}}}
```

   To act at an item, `scripts.entries.put` with `"runs":"OnItem"` and the settings `{"track":TRACK,"filter":"id == 0x80"}`, a
   filter as a lane takes it. `"Once"` starts the script at the first match of a recording, `"Each"` up to `per_minute`. The
   entry's `state` counts what fired and was left out.

6. Stop. With `sources` only those stop and the others go on. The answer has the run's name and range.

```json
{"tool":"execute","arguments":{"path":"capture.stop"}}
```

`session.keep_rules.set` holds the newest of a track, in RAM, and all around `Errors` of a decoder. The rest is lost (the
lane draws an overview, no data). No older Scopewright opens the project: ask. `list` tells what went,
`kept` what is kept. On a fault call `session.keep_rules.keep_recent` at once. `DiskFull` loses nothing: say so.

To catch a boot: record first, then switch the device's supply off and on (topic `devices`), then read.
`session.project.save_as` keeps the project in a file; it asks the person, unless you made the project. Topic `find` reads what was recorded.

`session.tapes.open_file` takes a whole MCAP, VCD, FST or GHW file. Some scopes of a simulation alone: `data.import` with the settings
`{"tech.vhrd.scopewright-readers.waves": {"scopes": ["top.cpu"]}}`.
It takes a sigrok capture (`.sr`) too. Saleae Logic 2: export raw data as Binary or CSV, then `data.import` with the importer
`saleae`; a `.sal` file is refused.
