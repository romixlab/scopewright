# Voltage, current and USB PD

A word in capitals stands for a value of an earlier answer. A meter is a source of numbers, such as `plug.current`. Its
switches and limits are the device's own commands.

1. What there is: the meters among the sources, then the power commands of the device.

```json
{"tool":"query","arguments":{"path":"session.sources.list"}}
```

```json
{"tool":"list","arguments":{"prefix":"devices.pw0.plug"}}
```

2. The level now, without a recording:

```json
{"tool":"execute","arguments":{"path":"session.inputs.reading","args":{"source":{"role":"pw0","path":"plug.current"},"over":"500 ms"}}}
```

3. Record it. Start before you switch something, so that the change is in the recording.

```json
{"tool":"execute","arguments":{"path":"capture.record","args":{"spec":{"sources":[{"role":"pw0","path":"plug.current"}],"onto":"Gathering"}}}}
```

4. Switch the supply off and on again. This waits for the person. The answer says what the device did.

```json
{"tool":"execute","arguments":{"path":"devices.pw0.plug.vbus_cycle","args":{"off":"500 ms"}}}
```

```json
{"tool":"execute","arguments":{"path":"capture.stop"}}
```

5. Least, most and mean of the whole recording, counted over every sample:

```json
{"tool":"query","arguments":{"path":"capture.ask","args":{"question":{"question":"stats","track":"plug.current"}}}}
```

6. The charge that flowed: the integral of a current, in ampere seconds. Of a power it is the energy. SERIES is the
   track.

```json
{"tool":"query","arguments":{"path":"capture.tracks","args":{"filter":{"source":{"role":"pw0","path":"plug.current"}},"limit":100}}}
```

```json
{"tool":"query","arguments":{"path":"capture.measure","args":{"track":"SERIES","range":{"start":"0 s","end":"3600 s"},"measure":"Integral"}}}
```

7. When it was over a limit. A level in a filter has its unit, in `capture.ask` it has none.

```json
{"tool":"query","arguments":{"path":"capture.items","args":{"query":{"track":"SERIES","range":{"start":"0 s","end":"3600 s"},"filter":{"types":[],"field":{"field":"value","op":"Gt","value":"200 mA"}},"limit":20,"detail":"Line"}}}}
```

## What to know

- Not every device has every meter. A device may also measure with a window and a deadband of its own: small changes
  then make no sample. `list` its commands before you say that nothing changed.
- A gap in a track is time that was not measured, not 0 A. Say so when you give a mean or a charge over it.
- A power supply on the bench is a device like any other: its outputs lie under `devices` and its role. An output may be
  armed by one program at a time, and may stop when that program leaves (topic `devices`).
- USB PD: a dongle that acts as a source has commands for what it offers. `list` its prefix. Its log of messages is a
  source; the decoder `usb-pd` makes offers, requests and receipts of it, with `session.sources.attach_decoder`.
- Tiles with a meter, the power switches, the pins and USB PD: `portwright-meter`, `portwright-power`, `portwright-pins`
  and `portwright-pd` for `layouts.open_widget` (topic `views`).
