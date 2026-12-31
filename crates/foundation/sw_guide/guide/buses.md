# UART, I2C, SPI, pins and logic lines

A word in capitals stands for a value of an earlier answer. A bus of a device has two sides. Its own commands set it up
and send: `devices.pw0.uart`, `devices.pw0.i2c` (topic `devices`). What comes back records as a track: take the source
from `session.sources.list` (topic `record`), then read its items (topic `find`).

- UART: a chunk of bytes per item, as text. A serial port of the PC is a device too: `hub.devices` lists it.
- I2C, SPI: each transfer you send through a device is an item with its bytes and outcome. What another master
  sends needs a logic analyzer.
- Pins: a rising or falling edge per item. A recording of every source leaves the pins out, so name them.

1. Which chips may sit at an I2C address, here 0x48. It is a guess: only the chip's own answer tells.

```json
{"tool":"query","arguments":{"path":"library.chips_at","args":{"address":72}}}
```

2. Read two bytes from register 0 of that chip. The person may be asked, as for every transfer.

```json
{"tool":"execute","arguments":{"path":"devices.pw0.i2c[0].i2c_read","args":{"addr":{"Seven":72},"kind":{"RepeatedStart":{"write":"00"}},"len":"2 B"}}}
```

3. The registers of a known chip by name. `library.regmaps` lists the chips.

```json
{"tool":"query","arguments":{"path":"library.regmap","args":{"id":"bq769x2","from":null}}}
```

4. Record a register over time, in its unit. The answer is its source; `unwatch` ends it, and the track stays.

```json
{"tool":"execute","arguments":{"path":"session.inputs.watch_register","args":{"bus":{"role":"pw0","path":"i2c[0]"},"address":8,"map":"bq769x2","register":"Cell 1 Voltage","every":"500 ms"}}}
```

```json
{"tool":"execute","arguments":{"path":"session.inputs.unwatch","args":{"source":{"role":"pw0","path":"i2c[0].0x08.Cell 1 Voltage"}}}}
```

5. Capture lines with a logic analyzer. `session.logic.analyzers` lists them, `session.logic.capabilities` their
   channels and rates. To start at an edge, `trigger` is
   `{"Stages":[{"Pattern":[{"channel":1,"when":"Falling"}]}]}`; its `channel` is a place in `channels`. JOB is the
   answer; the lane is there once the job is `Done`.

```json
{"tool":"execute","arguments":{"path":"session.logic.capture","args":{"analyzer":{"role":"la0","path":"logic"},"config":{"channels":[0,1],"rate":"1 MHz","samples":"4000 sample","pre_trigger":"0 sample","trigger":"Now","trigger_out":false}}}}
```

```json
{"tool":"query","arguments":{"path":"session.jobs.one","args":{"job":"JOB"}}}
```

6. Decode it. `uart`, `i2c` and `spi` read lines. `lines` in the answer names those the decoder takes; HASH and PARAMS
   are its `params_hash` and `params_initial`, for `uart` 115200 baud, 8N1. The lane is the source `logic:0-1`, its
   `channel` counts from 0 within the lane.

```json
{"tool":"query","arguments":{"path":"library.decoder","args":{"id":"uart"}}}
```

```json
{"tool":"execute","arguments":{"path":"session.sources.attach_lines","args":{"decoder":"uart","lines":[{"line":"rx","source":{"role":"la0","path":"logic:0-1"},"channel":1}],"params":{"type_hash":"HASH","bytes":"PARAMS"}}}}
```

`session.logic.stream` records lines without an end, `session.spi.watch` what a device sees on its SPI bus:
`session.jobs.cancel` stops both.
