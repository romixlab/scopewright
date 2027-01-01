# What the app can do

Each area: what it does, then the topic of `guide` with worked calls and the commands under it.

- Recording: sources of devices and sound inputs, live, several runs on one tape. Topic `record`; `capture`,
  `session.sources`, `session.tapes`.
- Reading: items by text or value, levels, statistics, a histogram, a spectrum as numbers. Topics `find` and `questions`;
  `capture`.
- Decoding: a decoder reads tracks and writes tracks. What there is: `library.decoders`, and `library.regmaps` for the
  registers of chips. Topic `analyses`; `session.sources.attach_decoder`.
- Circuit boards: what the parts and pins of a device's board are called, and what each pin carries. `library.boards`,
  `library.board`, `library.board_pins`.
- Analyses, each a lane under its track: event rate, filter, heat map, spectrogram, bursts, one series computed with
  another, a track per channel. Topic `analyses`; `session.analyses`.
- Scripts: read, compute, drive a device, decode a bus, check and report, within limits. Topic `scripts`; `scripts`,
  `capture.create_tracks`, `capture.wait_item`.
- Views: timeline, XY with the light of a CRT, spectrum, event table, histogram, a panel per part of a device; pages and
  layouts of them. Topic `views`; `layouts`, `view`, `picture`.
- Charts of numbers for a report, as SVG, PDF or PNG: Bode plot, fit, eye, chromatogram and more, with what is read from
  them. Topics `charts`, `chart-tiles`; `charts`.
- Tables of the project: results with units, files, notes; steps and recipes on them. Topics `data`, `steps`; `data`.
- Comparing: several open projects on one timeline, lined up by an event of each. `session.compare`, `session.align`;
  numbers side by side come from `capture.ask`, topic `questions`.
- Files: a project, topic `project`, `session.project`; sound files (WAV, FLAC, Ogg, Opus, MP3, M4A, AIFF, CAF, W64) placed on
  the timeline by their date or by hand, several on one lane too. Topic `sound`; `session.tapes.open_file`.
- Network captures (pcap, pcapng): packets by a filter, one packet as a tree, headers and connections as tracks. Topic
  `network`; `net`. Live packets of this PC: `traffic`. Cameras: `cameras`; `camera`.
- MCAP files (`.mcap`, of ROS 2 or Foxglove): numbers, states, logs and CAN frames as tracks, by `session.tapes.open_file`.
- VCD files (`.vcd`, of a simulation or a logic analyzer): each signal as a track, by `session.tapes.open_file`; some scopes
  alone by `data.import` with `{"tech.vhrd.scopewright-readers.vcd": {"scopes": ["top.cpu"]}}`.
- Export: samples, items, frames, levels and spectra to files (WAV, FLAC, NumPy, CSV, MCAP, raw IQ and more), as a job. Topic `sound`;
  `session.exports`.
- Sound: inputs with their level, rate and bits, under `session.inputs`; recorded and played in time with the rest.
- Devices: finding, naming, connecting them; every command a device has. Topic `devices`; `hub`, `devices`.
- Comments, markers and links on any place, undo of your own. Topic `views`; `session.threads`, `session.history`.
- Sharing a project with another PC by a link: the person alone, by File, Share by a link…; a project opened by one is only looked at.
- Who may do what: `actors.policy`, `actors.approvals`; `actors.stop` stops an agent, `actors.revoke` ends a grant. The app's
  own release: `updates.status`.

## Can it do this?

1. `guide` with `find` searches by the words of the job. Then `list` the prefix: it marks what this version lacks.

```json
{"tool":"list","arguments":{"prefix":"session.analyses"}}
```

2. `describe` tells the choices a command takes, such as the kinds of an analysis.

```json
{"tool":"describe","arguments":{"path":"session.analyses.start"}}
```

3. The decoders and what each reads:

```json
{"tool":"query","arguments":{"path":"library.decoders"}}
```

Not in the lists: some things are done by hand in the window alone. Say that no command does it and that you do not know
of one in the window. Never tell of a button or a menu you have not seen; `picture.take` shows what is there.

## Settings

A project may bring settings of its own: `data.settings`, topic `project`. No command changes the person's: they are in
the Settings window, which has a search. A shell on the app's computer prints each with its value and origin; a name
after `show` narrows it:

```sh
scopewright config show --origin
```
