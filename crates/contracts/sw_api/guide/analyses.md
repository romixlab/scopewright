# Analyses and decoders

An analysis runs as a job over a track and draws its result as a lane under it, for the person to see. The result is a
track of `capture.tracks`, whose `computed_from` names what it read; its items read like any other's (topic `find`). To
count or measure once, `capture.measure` needs no analysis.

1. The tracks: TRACK is an events track, SERIES one of kind Series.

```json
{"tool":"query","arguments":{"path":"capture.tracks","args":{"filter":{},"limit":100}}}
```

2. Start one. This counts a track's events in windows of 500 ms.

```json
{"tool":"execute","arguments":{"path":"session.analyses.start","args":{"track":"TRACK","settings":{"Rate":{"window":"500 ms","step":"500 ms"}}}}}
```

   The other settings are `Filter`, `HeatMap`, `Spectrogram`, `Bursts` and `Operator`; `describe` gives their fields.
   `Spectrogram` and `Bursts` need a series sampled at an even rate, and answer `NotSeries` for any other.

3. How far the job is. JOB is the answer of the start. An analysis of a track that still records keeps running.

```json
{"tool":"query","arguments":{"path":"session.jobs.one","args":{"job":"JOB"}}}
```

4. The results there are, with their settings.

```json
{"tool":"query","arguments":{"path":"session.analyses.list"}}
```

5. Take a result away again. `lane` is that of the list, 0 the first.

```json
{"tool":"execute","arguments":{"path":"session.analyses.drop","args":{"track":"TRACK","kind":"Rate","lane":0}}}
```

`session.analyses.recompute` runs a stale result again. The decoders the app knows, for `session.sources.attach_decoder`:

```json
{"tool":"query","arguments":{"path":"library.decoders"}}
```

`library.decoder` gives one with its inputs and parameters. A decoder's lane is read like any
other track, but no link leads to it.
