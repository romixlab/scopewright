# Analyse a sound recording

From a sound to figures and a file, without taking the samples out: the app counts and measures where the data is.

1. Open a sound file: WAV, FLAC, or Opus or Vorbis in Ogg (`.ogg`, `.oga`, `.opus`). FILE is its path;
   `session.jobs.one` says `Done` once it is read, and in `phase` what a damaged file lacks (`read, but ...`).
   `Ask` answers `SpillAsked` for a large one: `First` in its place moves the session to disk, then reads. A project
   of recordings: `session.open`.

```json
{"tool":"execute","arguments":{"path":"session.tapes.open_file","args":{"path":"FILE","spill":"Ask"}}}
```

```json
{"tool":"query","arguments":{"path":"capture.tracks","args":{"filter":{"name":"Sound"},"limit":100}}}
```

2. The person's presets for clicks: "Ice crackle" for short clicks over a loud background, "Clicks" for single ones in
   quiet. SETTINGS is the `settings` of one, given back whole; change a field if the result needs it.

```json
{"tool":"query","arguments":{"path":"session.analyses.presets"}}
```

3. Find the bursts of SERIES, the sound. JOB is the answer.

```json
{"tool":"execute","arguments":{"path":"session.analyses.start","args":{"track":"SERIES","settings":"SETTINGS"}}}
```

```json
{"tool":"query","arguments":{"path":"session.jobs.one","args":{"job":"JOB"}}}
```

4. The result is a track of spans, one per burst, named after the sound: `Sound bursts`; `capture.tracks` lists it too.
   The count, and the least, most, mean and percentiles of `peak`, `rise`, `energy`, `centroid`, `ratio`, `(length)` and
   `(interval)`. Several sounds in the project: give a question the `run` too.

```json
{"tool":"query","arguments":{"path":"capture.ask","args":{"question":{"question":"stats","track":"Sound bursts"}}}}
```

```json
{"tool":"batch","arguments":{"calls":[{"path":"capture.ask","args":{"question":{"question":"histogram","track":"Sound bursts","field":"(interval)","bins":20}}},{"path":"capture.ask","args":{"question":{"question":"buckets","track":"Sound bursts","field":"peak","buckets":10}}}]}}
```

5. Without an analysis: where the sound passes a level, 1 being full scale. A click rings around the level: with `gap`
   matches nearer to each other are one row.

```json
{"tool":"query","arguments":{"path":"capture.ask","args":{"question":{"question":"search","track":"Sound","above":0.1,"gap":"5ms","limit":20}}}}
```

6. Samples as numbers, for a short span: blocks of 1,024, each with its `start` and exact `rate`. Until `ended`, call
   again with the `last` of the last block as `after` in `spec`.

```json
{"tool":"follow","arguments":{"path":"capture.samples","args":{"spec":{"track":"SERIES","channel":0,"range":{"start":"0 s","end":"0.1 s"}}},"wait_ms":5000}}
```

7. All of it as a file. The formats a track goes to, with the reason where one does not:

```json
{"tool":"query","arguments":{"path":"session.exports.offers","args":{"track":"SERIES"}}}
```

   Samples go to `arrow`, `wav`, `flac`, `npz` (NumPy) and `csv`, bursts to `arrow`, `csv` and `json` as `Items`.
   `arrow` keeps the stored numbers with their scale, runs and gaps apart, for Polars and pandas. There is no Parquet.
   The person is asked. A relative path is in the projects folder; the answer is a job.
   With a shell on the app's computer, `scopewright export bench.wwt "Sound" --format arrow -o sound.arrow` writes a
   saved project's track without the app.

```json
{"tool":"execute","arguments":{"path":"session.exports.start","args":{"what":{"Series":{"track":"SERIES","span":null,"channels":[]}},"format":"tech.vhrd.scopewright/npz","settings":"","path":"sound","files":[]}}}
```

What no command computes, a script does: topic `scripts`. A spectrogram: topic `analyses`.
