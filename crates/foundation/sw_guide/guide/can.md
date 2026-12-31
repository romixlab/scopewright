# CAN buses

A word in capitals stands for a value of an earlier answer. A bus records as a track of frames, an event each. A log
(candump, Vector ASC, pcapng, MCAP) opens as such a track per bus with `session.tapes.open_file`.

1. Record a bus until `capture.stop`. `session.sources.list` names the buses there are.

```json
{"tool":"execute","arguments":{"path":"capture.record","args":{"spec":{"sources":[{"role":"can0","path":"can[0].rx"}],"onto":"Gathering"}}}}
```

2. Its track; TRACK is the one of the frames.

```json
{"tool":"query","arguments":{"path":"capture.tracks","args":{"filter":{"source":{"role":"can0","path":"can[0].rx"}},"limit":100}}}
```

3. Read the frames of one identifier, in hex as the answers show it. `in_range` counts all that match.

```json
{"tool":"query","arguments":{"path":"capture.items","args":{"query":{"track":"TRACK","range":{"start":"0 s","end":"3600 s"},"filter":{"types":[],"field":{"field":"id","op":"Eq","value":"0x101"}},"limit":20,"detail":"Line"}}}}
```

4. Stop, then keep a range of identifiers as a lane the person sees, here 0x100 to 0x10F. The bounds are plain numbers
   and lie outside the range themselves. An identifier of 29 bits is the field `frame.id.Extended`; `capture.fields`
   lists what there is.

```json
{"tool":"execute","arguments":{"path":"capture.stop"}}
```

```json
{"tool":"execute","arguments":{"path":"session.analyses.start","args":{"track":"TRACK","settings":{"Filter":{"filter":{"field":"frame.id.Standard","above":255.5,"below":271.5},"label":"IDs 0x100-0x10F"}}}}}
```

5. Signals by name: put the DBC file into the project, read what it says, then attach it. `lanes` are names that
   `session.can.dbc` gave. Without them there is only the track of decoded messages.

```json
{"tool":"execute","arguments":{"path":"data.put_file","args":{"part":{"path":"files/can/engine.dbc","at":"0 B","content":{"Text":"BO_ 256 Engine: 8 Ecu\n SG_ Speed : 0|16@1+ (0.25,0) [0|16000] \"rpm\" Dash\n"},"is_last":true,"replace":false}}}}
```

```json
{"tool":"query","arguments":{"path":"session.can.dbc","args":{"file":"files/can/engine.dbc"}}}
```

```json
{"tool":"execute","arguments":{"path":"session.can.attach_dbc","args":{"frames":{"role":"can0","path":"can[0].rx"},"file":"files/can/engine.dbc","lanes":["Engine.Speed"]}}}
```

6. Send a frame. It acts on a real bus, so the person may be asked. `Ok` says that the device took it, not that a node
   acknowledged it.

```json
{"tool":"execute","arguments":{"path":"session.can.send","args":{"bus":{"role":"can0","path":"can[0]"},"frame":{"id":{"Standard":257},"kind":"Data","data":"0102"}}}}
```

## What to know

- `session.can.send_every` repeats a frame until `session.can.stop_sending` or until you disconnect.
  `session.can.sending` lists what repeats now.
- Lost frames are a gap of the track, never silence. Errors and the state of the bus are the sources
  `can[0].bus_errors` and `can[0].status`, where the device has them.
- The bit rate and the mode of a bus are the device's own commands, under `devices.can0` (topic `devices`).
- The tile `can-bus` (topic `views`) shows a row per identifier.
- Bus load over time, a row per identifier: topic `chart-tiles`. A log for other programs: `session.exports`, topic
  `sound` has the calls.
