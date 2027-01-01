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

   The other settings are `Filter`, `HeatMap`, `Packets`, `Spectrogram`, `Bursts`, `BurstGroups` and `Operator`;
   `describe` gives their fields. `Packets` filters a network capture (guide `network`).
   `Spectrogram` and `Bursts` need a series sampled at an even rate, a sound (6), and answer `NotSeries` for any other.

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

   A filter of a lane makes no track: `session.lane_filters.set` dims what does not match, on any track of items. `session.lane_filters.fields`
   names what the text may use, `session.lane_filters.list` counts the matches until `is_final`. Such a text is `id == 0x123 && length > 4`.

6. A sound: FILE is the path of a sound file (WAV, FLAC, Ogg, MP3, M4A, AIFF, CAF, W64). The answer names the job that reads it; the track is there once
   `session.jobs.one` says `Done`. `Ask` reads no large file at once: it answers `SpillAsked`; `First` in its place moves the session to disk, then reads.

```json
{"tool":"execute","arguments":{"path":"session.tapes.open_file","args":{"path":"FILE","spill":"Ask"}}}
```

```json
{"tool":"query","arguments":{"path":"capture.tracks","args":{"filter":{"name":"sound"},"limit":100}}}
```

7. Its spectrogram and its bursts, with the settings the app starts with. Every field is needed.

```json
{"tool":"execute","arguments":{"path":"session.analyses.start","args":{"track":"SERIES","settings":{"Spectrogram":{"fft":"4096 sample","window":"Hann","overlap":"3072 sample","engine":"RustFft","channel":0}}}}}
```

```json
{"tool":"execute","arguments":{"path":"session.analyses.start","args":{"track":"SERIES","settings":{"Bursts":{"channel":0,"short":"250 us","long":"500 ms","level":{"on":"-70 dB","off":"-76 dB"},"ratio":{"on":"12 dB","off":"6 dB"},"gap":"5 ms","longest":"1 s","fft":"256 sample"}}}}}
```

8. What the numbers of a track mean as an orientation, a quaternion, three angles or a matrix; `why` where they mean none.

```json
{"tool":"query","arguments":{"path":"session.orientations.get","args":{"track":"SERIES"}}}
```

   `session.orientations.set` says it: `form` with where each number is read, `direction`, the axis `up`, the `mounting` in degrees.
   `clear` takes that away, `set_model` chooses the mesh that turns. `find` ranks the conventions by the accelerometer and gyroscope
   recorded beside it; with a `doubt` ask for the motion in `words`. Let the person confirm an answer before you `set` it.

Bursts to figures and a file: topic `sound`. `session.analyses.recompute` runs a stale result again. The decoders the app knows, for `session.sources.attach_decoder`:

```json
{"tool":"query","arguments":{"path":"library.decoders"}}
```

`library.decoder` gives one with its inputs and parameters. A decoder's lane is read like any
other track, but no link leads to it.
