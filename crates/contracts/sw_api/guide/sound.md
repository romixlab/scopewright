# Analyse a sound recording

"What is this sound?": start with its bursts (1 to 4), then its tones (5). The app measures where the data is; take no
samples out for it.

1. Open a sound file, FILE: WAV, FLAC, Ogg, MP3, M4A, AIFF, CAF or W64. `session.jobs.one` says `Done` once it is read, and in
   `phase` what a damaged file lacks. `Ask` answers `SpillAsked` for a large one: `First` moves the session to disk first.

```json
{"tool":"execute","arguments":{"path":"session.tapes.open_file","args":{"path":"FILE","spill":"Ask"}}}
```

```json
{"tool":"query","arguments":{"path":"capture.tracks","args":{"filter":{"name":"Sound"},"limit":100}}}
```

2. The person's presets: "Ice crackle" for short clicks over a loud background, "Clicks" for single ones in quiet.
   SETTINGS is the `settings` of one, given back whole; change a field if needed.

```json
{"tool":"query","arguments":{"path":"session.analyses.presets"}}
```

3. The analysis `Bursts` of SERIES, the sound. JOB is the answer.

```json
{"tool":"execute","arguments":{"path":"session.analyses.start","args":{"track":"SERIES","settings":"SETTINGS"}}}
```

```json
{"tool":"query","arguments":{"path":"session.jobs.one","args":{"job":"JOB"}}}
```

4. The result is a track, `Sound bursts`, a span per burst. Statistics of `peak`, `rise`, `energy`, `centroid`, `ratio`,
   `(length)` and `(interval)`. Several sounds in the project: give a question the `run` too.

```json
{"tool":"query","arguments":{"path":"capture.ask","args":{"question":{"question":"stats","track":"Sound bursts"}}}}
```

```json
{"tool":"batch","arguments":{"calls":[{"path":"capture.ask","args":{"question":{"question":"histogram","track":"Sound bursts","field":"(interval)","bins":20}}},{"path":"capture.ask","args":{"question":{"question":"buckets","track":"Sound bursts","field":"peak","buckets":10,"fields":["count","most"]}}}]}}
```

5. A tone in time: per step the strongest one and the level in a few bands. Then where the sound passes a level, 1 being
   full scale; matches nearer than `gap` are one row.

```json
{"tool":"query","arguments":{"path":"capture.ask","args":{"question":{"question":"tones","track":"Sound","steps":20,"bands":4}}}}
```

```json
{"tool":"query","arguments":{"path":"capture.ask","args":{"question":{"question":"search","track":"Sound","above":0.1,"gap":"5ms","limit":20}}}}
```

6. Samples as numbers, for a short span: blocks of 1,024, each with its `start` and exact `rate`. Until `ended`, call
   again with the `last` of the last block as `after` in `spec`.

```json
{"tool":"follow","arguments":{"path":"capture.samples","args":{"spec":{"track":"SERIES","channel":0,"range":{"start":"0 s","end":"0.1 s"}}},"wait_ms":5000}}
```

   What no question answers: the Python package `scopewright` reads a saved project (`bench.wwt`) into numpy.

```python
import scopewright as sw
sound = sw.open("bench.wwt")["FILE NAME"]["Sound"].samples(0.0, "0.5 s")
levels, rate = sound.scaled(), sound.rate
```

7. All of it as a file. The formats a track goes to, with the reason where one does not:

```json
{"tool":"query","arguments":{"path":"session.exports.offers","args":{"track":"SERIES"}}}
```

   Samples go to `arrow`, `wav`, `flac`, `npz` (NumPy) and `csv`, bursts to `arrow`, `csv` and `json` as `Items`.
   Raw: `iq`, or `sigmf` with `x.sigmf-meta` in `files`.
   `arrow` keeps the stored numbers, runs and gaps apart, for Polars and pandas. There is no Parquet.
   The person is asked. A relative path is in the projects folder; the answer is a job.
   In a shell: `scopewright export bench.wwt "Sound" --format arrow -o sound.arrow`.

```json
{"tool":"execute","arguments":{"path":"session.exports.start","args":{"what":{"Series":{"track":"SERIES","span":null,"channels":[]}},"format":"tech.vhrd.scopewright/npz","settings":"","path":"sound","files":[]}}}
```

What no command computes, a script does: topic `scripts`. A spectrogram: topic `analyses`.
